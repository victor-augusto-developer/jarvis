import hashlib
import hmac
import json
import os
import sys
import time
from pathlib import Path

from applications import open_application
from files import manage_files
from system import get_system_info

_seen_capabilities = set()


def _resolve_path(raw_path):
    return str(Path(raw_path).expanduser().resolve(strict=False))


def _operation_descriptor(tool, arguments):
    if tool == "get_system_info":
        return "system_info", "system"
    if tool == "open_application":
        name = str(arguments.get("name", "")).strip()
        if not name:
            raise ValueError("Application name is required.")
        return "open_application", name
    if tool != "manage_files":
        raise ValueError(f"Unknown tool: {tool}")

    operation = arguments.get("operation")
    path = arguments.get("path")
    if not isinstance(path, str) or not path.strip():
        raise ValueError("File operation and path are required.")
    operation_map = {
        "list": "list_directory",
        "read": "read_file",
        "create_file": "create_file",
        "write": "edit_file",
        "move": "rename_file",
        "delete": "delete_file",
        "create_directory": "create_directory",
    }
    if operation not in operation_map:
        raise ValueError(f"Unsupported file operation: {operation}")
    resource = _resolve_path(path)
    if operation == "move":
        destination = arguments.get("destination")
        if not isinstance(destination, str) or not destination.strip():
            raise ValueError("Destination is required for move.")
        resource = f"{resource} -> {_resolve_path(destination)}"
    return operation_map[operation], resource


def _is_sensitive_resource(resource):
    names = {
        ".env",
        ".netrc",
        "id_rsa",
        "id_ed25519",
        "credentials",
        "credentials.json",
        "secrets",
        "secrets.json",
        "known_hosts",
    }
    directories = {".ssh", ".gnupg", ".aws", ".azure", ".kube", ".pki", "keychains"}
    for part in Path(resource).parts:
        normalized = part.lower()
        if normalized in directories or normalized in names:
            return True
        if normalized.endswith((".pem", ".p12", ".pfx", ".key")):
            return True
    return False


def _validate_capability(request, tool, arguments):
    capability = request.get("capability")
    if not isinstance(capability, dict):
        raise PermissionError("A Rust-issued authorization capability is required.")
    claims = capability.get("claims")
    signature = capability.get("signature")
    key = os.environ.get("JARVIS_CAPABILITY_KEY")
    if not isinstance(claims, dict) or not isinstance(signature, str) or not key:
        raise PermissionError("Authorization capability is invalid.")
    expected_operation, expected_resource = _operation_descriptor(tool, arguments)
    if (
        claims.get("operation") != expected_operation
        or claims.get("resource") != expected_resource
        or claims.get("id") != request.get("operation_id")
    ):
        raise PermissionError("Authorization does not cover this operation and resource.")
    expires_at = claims.get("expires_at")
    now = int(time.time())
    if not isinstance(expires_at, int) or expires_at <= now or expires_at > now + 60:
        raise PermissionError("Authorization capability is expired or has an invalid lifetime.")
    if _is_sensitive_resource(expected_resource):
        raise PermissionError("Access to credential and protected-data paths is blocked.")

    payload = json.dumps(claims, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    expected_signature = hmac.new(
        bytes.fromhex(key),
        payload,
        hashlib.sha256,
    ).hexdigest()
    if not hmac.compare_digest(signature, expected_signature):
        raise PermissionError("Authorization capability signature is invalid.")
    if claims["id"] in _seen_capabilities:
        raise PermissionError("Authorization capability has already been used.")
    _seen_capabilities.add(claims["id"])


def dispatch(request):
    if not isinstance(request, dict):
        return {
            "operation_id": None,
            "status": "error",
            "message": "Request must be a JSON object.",
        }

    operation_id = request.get("operation_id")
    tool = request.get("tool")
    arguments = request.get("arguments", {})
    if not isinstance(arguments, dict):
        return {
            "operation_id": operation_id,
            "status": "error",
            "message": "Tool arguments must be a JSON object.",
        }
    try:
        _validate_capability(request, tool, arguments)
        if tool == "open_application":
            result = open_application(arguments)
        elif tool == "get_system_info":
            result = get_system_info()
        elif tool == "manage_files":
            result = manage_files(arguments)
        else:
            return {
                "operation_id": operation_id,
                "status": "error",
                "message": f"Unknown tool: {tool}",
            }
        return {
            "operation_id": operation_id,
            "status": "success",
            "result": result,
            "message": "Operation completed.",
        }
    except Exception as error:
        return {
            "operation_id": operation_id,
            "status": "error",
            "message": str(error),
        }


def main():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
            response = dispatch(request)
        except json.JSONDecodeError as error:
            response = {
                "operation_id": None,
                "status": "error",
                "message": f"Invalid JSON request: {error}",
            }
        print(json.dumps(response, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
