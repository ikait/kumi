#!/usr/bin/env python3
import argparse
import fcntl
import os
import pathlib
import re
import signal
import stat
import sys
import time


LOCK_NAME = re.compile(r"[A-Za-z0-9_.-]+")


class LockPathError(Exception):
    pass


def open_private_root(path: pathlib.Path) -> int:
    if not path.is_absolute():
        raise LockPathError("lock root must be absolute")
    try:
        os.mkdir(path, 0o700)
    except FileExistsError:
        pass
    except OSError as error:
        raise LockPathError(f"could not create lock root: {error.strerror}") from error

    try:
        path_stat = os.lstat(path)
    except OSError as error:
        raise LockPathError(f"could not inspect lock root: {error.strerror}") from error
    if not stat.S_ISDIR(path_stat.st_mode):
        raise LockPathError("lock root is not a directory")
    if path_stat.st_uid != os.geteuid():
        raise LockPathError("lock root is not owned by the effective uid")
    if stat.S_IMODE(path_stat.st_mode) != 0o700:
        raise LockPathError("lock root mode must be 0700")

    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
    try:
        root_fd = os.open(path, flags)
    except OSError as error:
        raise LockPathError(f"could not safely open lock root: {error.strerror}") from error
    opened_stat = os.fstat(root_fd)
    if (opened_stat.st_dev, opened_stat.st_ino) != (path_stat.st_dev, path_stat.st_ino):
        os.close(root_fd)
        raise LockPathError("lock root identity changed while opening")
    return root_fd


def open_lock_file(root_fd: int, name: str) -> int:
    if LOCK_NAME.fullmatch(name) is None or name in {".", ".."}:
        raise LockPathError("invalid lock file name")
    flags = os.O_RDWR | os.O_CREAT | os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC
    try:
        lock_fd = os.open(name, flags, 0o600, dir_fd=root_fd)
    except OSError as error:
        raise LockPathError(f"could not safely open lock file: {error.strerror}") from error
    file_stat = os.fstat(lock_fd)
    if not stat.S_ISREG(file_stat.st_mode):
        os.close(lock_fd)
        raise LockPathError("lock path is not a regular file")
    if file_stat.st_uid != os.geteuid():
        os.close(lock_fd)
        raise LockPathError("lock file is not owned by the effective uid")
    if stat.S_IMODE(file_stat.st_mode) != 0o600:
        os.close(lock_fd)
        raise LockPathError("lock file mode must be 0600")
    return lock_fd


def prepare_root(path: pathlib.Path) -> int:
    root_fd = open_private_root(path)
    os.close(root_fd)
    return 0


def clear_owned_record(lock_fd: int, token: str) -> None:
    os.lseek(lock_fd, 0, os.SEEK_SET)
    lines = os.read(lock_fd, 4096).decode("utf-8", "replace").splitlines()
    if f"token={token}" in lines:
        os.ftruncate(lock_fd, 0)
        os.fsync(lock_fd)


def hold_lock(root: pathlib.Path, name: str, token: str, owner: str, parent_pid: int) -> int:
    root_fd = -1
    lock_fd = -1
    owns_lock = False
    release_requested = False

    def request_release(_signum: int, _frame: object) -> None:
        nonlocal release_requested
        release_requested = True

    signal.signal(signal.SIGINT, signal.SIG_IGN)
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    signal.signal(signal.SIGUSR1, request_release)
    try:
        root_fd = open_private_root(root)
        lock_fd = open_lock_file(root_fd, name)
        try:
            fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("busy", flush=True)
            return 3
        owns_lock = True
        os.ftruncate(lock_fd, 0)
        os.lseek(lock_fd, 0, os.SEEK_SET)
        os.write(lock_fd, f"pid={parent_pid}\ntoken={token}\nowner={owner}\n".encode())
        os.fsync(lock_fd)
        print("ready", flush=True)

        while not release_requested:
            if os.getppid() != parent_pid:
                break
            try:
                os.kill(parent_pid, 0)
            except ProcessLookupError:
                break
            time.sleep(0.02)
        return 0
    except LockPathError as error:
        print(f"error:{error}", flush=True)
        return 2
    finally:
        if owns_lock:
            clear_owned_record(lock_fd, token)
            fcntl.flock(lock_fd, fcntl.LOCK_UN)
        if lock_fd >= 0:
            os.close(lock_fd)
        if root_fd >= 0:
            os.close(root_fd)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    prepare = subparsers.add_parser("prepare-root")
    prepare.add_argument("root", type=pathlib.Path)
    hold = subparsers.add_parser("hold")
    hold.add_argument("root", type=pathlib.Path)
    hold.add_argument("name")
    hold.add_argument("token")
    hold.add_argument("owner")
    hold.add_argument("parent_pid", type=int)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.command == "prepare-root":
        try:
            return prepare_root(args.root)
        except LockPathError as error:
            print(error, file=sys.stderr)
            return 2
    return hold_lock(args.root, args.name, args.token, args.owner, args.parent_pid)


if __name__ == "__main__":
    raise SystemExit(main())
