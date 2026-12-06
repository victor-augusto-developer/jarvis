import platform
import shutil
import subprocess
from pathlib import Path


def open_application(arguments):
    name = str(arguments.get("name", "")).strip()
    if not name:
        raise ValueError("Application name is required.")
    system = platform.system()

    if system == "Windows":
        subprocess.Popen([name], shell=False)
    elif system == "Darwin":
        subprocess.Popen(["open", "-a", name])
    else:
        executable = shutil.which(name)
        if executable:
            subprocess.Popen([executable])
            return {"application": name, "platform": system}

        desktop_name = name if name.endswith(".desktop") else f"{name}.desktop"
        if shutil.which("gtk-launch"):
            subprocess.Popen(["gtk-launch", desktop_name])
            return {"application": desktop_name, "platform": system}
        raise FileNotFoundError(f"Application not found: {name}")
    return {"application": name, "platform": system}
