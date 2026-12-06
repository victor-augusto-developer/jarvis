from pathlib import Path
import shutil

MAX_FILE_BYTES = 1_000_000


def manage_files(arguments):
    operation = arguments.get("operation")
    path_value = arguments.get("path")
    if not operation or not path_value:
        raise ValueError("File operation and path are required.")

    path = Path(path_value).expanduser().resolve()
    if operation == "list":
        if not path.is_dir():
            raise NotADirectoryError(str(path))
        if sum(1 for _ in path.iterdir()) > 10000:
            raise ValueError("Directory contains too many entries to list safely.")
        return {
            "path": str(path),
            "entries": sorted(
                [
                    {"name": item.name, "type": "directory" if item.is_dir() else "file"}
                    for item in path.iterdir()
                ],
                key=lambda item: item["name"].lower(),
            ),
        }
    if operation == "create_file":
        content = arguments.get("content", "")
        if not isinstance(content, str) or len(content.encode("utf-8")) > 1_000_000:
            raise ValueError("File content exceeds the 1 MB limit.")
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("x", encoding="utf-8") as file:
            file.write(content)
        return {"path": str(path), "operation": "create_file"}
    if operation == "create_directory":
        path.mkdir(parents=True, exist_ok=True)
        return {"path": str(path), "operation": "create_directory"}
    if operation == "read":
        with path.open("rb") as file:
            content = file.read(MAX_FILE_BYTES + 1)
        if len(content) > MAX_FILE_BYTES:
            raise ValueError("File exceeds the 1 MB read limit.")
        return {"path": str(path), "content": content.decode("utf-8")}
    if operation == "write":
        content = arguments.get("content", "")
        if not isinstance(content, str) or len(content.encode("utf-8")) > 1_000_000:
            raise ValueError("File content exceeds the 1 MB limit.")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
        return {"path": str(path), "operation": "write"}
    if operation == "move":
        destination_value = arguments.get("destination")
        if not destination_value:
            raise ValueError("Destination is required for move.")
        destination = Path(destination_value).expanduser().resolve()
        destination.parent.mkdir(parents=True, exist_ok=True)
        if destination.exists() or destination.is_symlink():
            raise FileExistsError(str(destination))
        path.rename(destination)
        return {"source": str(path), "destination": str(destination), "operation": "move"}
    if operation == "delete":
        if path.parent == path or path == Path.home() or str(path) in {"/", "C:\\"}:
            raise PermissionError("Critical directories cannot be deleted.")
        if path.is_dir():
            shutil.rmtree(path)
        else:
            path.unlink(missing_ok=True)
        return {"path": str(path), "operation": "delete"}
    raise ValueError(f"Unsupported file operation: {operation}")
