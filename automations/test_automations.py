import unittest
import json
import hashlib
import hmac
import runpy
import subprocess
import sys
import time
from pathlib import Path
from types import SimpleNamespace
from tempfile import TemporaryDirectory
from unittest.mock import patch

import applications
from files import manage_files
from main import dispatch

CAPABILITY_KEY = "3b" * 32


def signed_request(tool, arguments, operation, resource, operation_id=None):
    operation_id = operation_id or f"test-{time.time_ns()}"
    claims = {
        "id": operation_id,
        "operation": operation,
        "resource": resource,
        "expires_at": int(time.time()) + 30,
    }
    payload = json.dumps(claims, ensure_ascii=False, separators=(",", ":")).encode()
    signature = hmac.new(bytes.fromhex(CAPABILITY_KEY), payload, hashlib.sha256).hexdigest()
    return {
        "operation_id": operation_id,
        "tool": tool,
        "arguments": arguments,
        "capability": {"claims": claims, "signature": signature},
    }


class OpenApplicationTests(unittest.TestCase):
    @patch("applications.platform.system", return_value="Windows")
    @patch("applications.subprocess.Popen")
    def test_windows_launch_does_not_interpret_shell_metacharacters(
        self, popen, _platform
    ):
        applications.open_application({"name": "calc & whoami"})

        popen.assert_called_once_with(["calc & whoami"], shell=False)


class FileOperationTests(unittest.TestCase):
    def test_create_file_does_not_overwrite_existing_content(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "existing.txt"
            path.write_text("keep this", encoding="utf-8")

            with self.assertRaises(FileExistsError):
                manage_files({
                    "operation": "create_file",
                    "path": str(path),
                    "content": "replace this",
                })

            self.assertEqual(path.read_text(encoding="utf-8"), "keep this")

    def test_move_does_not_replace_an_existing_destination(self):
        with TemporaryDirectory() as directory:
            source = Path(directory) / "source.txt"
            destination = Path(directory) / "destination.txt"
            source.write_text("source", encoding="utf-8")
            destination.write_text("destination", encoding="utf-8")

            with self.assertRaises(FileExistsError):
                manage_files({
                    "operation": "move",
                    "path": str(source),
                    "destination": str(destination),
                })

            self.assertTrue(source.exists())
            self.assertEqual(destination.read_text(encoding="utf-8"), "destination")

    def test_read_rejects_files_over_the_memory_limit(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "large.txt"
            path.write_bytes(b"x" * 1_000_001)

            with self.assertRaisesRegex(ValueError, "1 MB read limit"):
                manage_files({"operation": "read", "path": str(path)})


class DispatchTests(unittest.TestCase):
    def test_rejects_non_object_requests_and_arguments(self):
        self.assertEqual(dispatch([])["status"], "error")
        response = dispatch({"tool": "manage_files", "arguments": []})
        self.assertEqual(response["status"], "error")
        self.assertEqual(response["message"], "Tool arguments must be a JSON object.")

    def test_requires_a_signed_rust_capability_before_dispatch(self):
        response = dispatch({"tool": "get_system_info", "arguments": {}})
        self.assertEqual(response["status"], "error")
        self.assertIn("capability", response["message"])

    def test_rejects_forged_and_resource_mismatched_capabilities(self):
        request = signed_request(
            "get_system_info", {}, "system_info", "system"
        )
        request["capability"]["signature"] = "0" * 64
        with patch.dict("os.environ", {"JARVIS_CAPABILITY_KEY": CAPABILITY_KEY}):
            self.assertEqual(dispatch(request)["status"], "error")

            request = signed_request(
                "manage_files",
                {"operation": "read", "path": "/tmp/allowed.txt"},
                "read_file",
                "/tmp/allowed.txt",
            )
            request["arguments"]["path"] = "/tmp/other.txt"
            self.assertEqual(dispatch(request)["status"], "error")

    def test_valid_capability_dispatches_once_and_cannot_be_replayed(self):
        request = signed_request("get_system_info", {}, "system_info", "system")
        with patch.dict("os.environ", {"JARVIS_CAPABILITY_KEY": CAPABILITY_KEY}):
            self.assertEqual(dispatch(request)["status"], "success")
            self.assertEqual(dispatch(request)["status"], "error")

    def test_process_continues_after_valid_json_with_invalid_shape(self):
        script = Path(__file__).with_name("main.py")
        request = signed_request("get_system_info", {}, "system_info", "system")
        result = subprocess.run(
            [sys.executable, str(script)],
            input=f'[]\n{json.dumps(request)}\n',
            capture_output=True,
            text=True,
            check=True,
            env={**__import__("os").environ, "JARVIS_CAPABILITY_KEY": CAPABILITY_KEY},
        )

        responses = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(responses), 2)
        self.assertEqual(responses[0]["status"], "error")
        self.assertEqual(responses[1]["status"], "success")


class VoiceTests(unittest.TestCase):
    def test_raw_audio_stream_is_read_with_supported_signature(self):
        class FakeStream:
            def __enter__(self):
                return self

            def __exit__(self, *_args):
                return False

            def read(self, frames):
                self.frames = frames
                raise KeyboardInterrupt

        stream = FakeStream()
        sounddevice = SimpleNamespace(
            RawInputStream=lambda **_kwargs: stream,
        )
        vosk = SimpleNamespace(
            KaldiRecognizer=lambda *_args: object(),
            Model=lambda *_args: object(),
        )

        with TemporaryDirectory() as model_dir:
            with patch.dict(
                "sys.modules",
                {"sounddevice": sounddevice, "vosk": vosk},
            ), patch.dict("os.environ", {"VOSK_MODEL_PATH": model_dir}):
                runpy.run_path(str(Path(__file__).with_name("voice.py")))

        self.assertEqual(stream.frames, 8000)


if __name__ == "__main__":
    unittest.main()
