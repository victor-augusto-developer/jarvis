import os
import platform


def get_system_info():
    info = {
        "system": platform.system(),
        "release": platform.release(),
        "version": platform.version(),
        "architecture": platform.machine(),
        "processor": platform.processor(),
        "python": platform.python_version(),
    }
    try:
        import psutil

        memory = psutil.virtual_memory()
        info.update(
            {
                "memory_total_bytes": memory.total,
                "memory_available_bytes": memory.available,
                "process_count": len(psutil.pids()),
            }
        )
    except ImportError:
        info["process_count"] = None
    return info
