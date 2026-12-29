#!/usr/bin/env python3
"""Directory-FD-confined staging and publication for parity artifacts.

This local development helper enforces only that the captured output parent and
reusable default output are owned by the effective UID and have no POSIX group/world write bits.
The private wrapper and payload directories use mode 0700.

The final unlinkat remains name-resolving rather than inode-conditional.
Malicious or uncooperative processes running under the same effective UID are outside this threat model.
Principals granted write access through ACLs or other mechanisms outside POSIX mode bits are outside this threat model.
"""

import argparse
import ctypes
import errno
import hmac
import json
import os
import pathlib
import platform
import secrets
import stat
import subprocess
import sys


GENERATED_FILES = (
    "swift-passing-scroll.json",
    "swift-failed-layout.json",
    "kotlin-passing-scroll.json",
    "kotlin-failed-layout.json",
    "parity-manifest.json",
)
PAYLOAD_NAME = "payload"

DIRECTORY_OPEN_FLAGS = (
    os.O_RDONLY
    | getattr(os, "O_DIRECTORY", 0)
    | getattr(os, "O_NOFOLLOW", 0)
    | getattr(os, "O_CLOEXEC", 0)
)
FILE_OPEN_FLAGS = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)


class ParityIOError(Exception):
    pass


def _absolute(path):
    return pathlib.Path(os.path.abspath(os.fspath(path)))


def _validate_target_path(target, repo_root):
    target = _absolute(target)
    repo_root = pathlib.Path(repo_root).resolve()
    home = pathlib.Path.home().resolve()
    resolved_target = target.resolve(strict=False)
    if target == pathlib.Path("/") or resolved_target in (pathlib.Path("/"), repo_root, home):
        raise ParityIOError(f"unsafe output directory: {target}")
    if target.name in ("", ".", ".."):
        raise ParityIOError(f"unsafe output directory basename: {target}")
    if target.is_symlink():
        raise ParityIOError(f"unsafe output directory symlink: {target}")
    if target.parent.is_symlink():
        raise ParityIOError(f"unsafe output directory parent symlink: {target.parent}")
    if not target.parent.is_dir():
        raise ParityIOError(f"output directory parent does not exist: {target.parent}")
    return target


def _reject_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON object key is not allowed: {key}")
        result[key] = value
    return result


def _stat_at(parent_fd, name):
    try:
        return os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
    except FileNotFoundError:
        return None


def _metadata_identity(metadata):
    return (metadata.st_dev, metadata.st_ino, metadata.st_mode)


def _metadata_token(identity):
    return b"".join(value.to_bytes(16, byteorder="big", signed=False) for value in identity)


def _metadata_matches(expected, actual):
    return hmac.compare_digest(
        _metadata_token(expected),
        _metadata_token(_metadata_identity(actual)),
    )


def _require_owned_non_writable_directory(metadata, label):
    if (
        not stat.S_ISDIR(metadata.st_mode)
        or metadata.st_uid != os.geteuid()
        or metadata.st_mode & 0o022
    ):
        raise ParityIOError(
            f"{label} must be owned by the effective uid and have no POSIX group/world write bits"
        )


def _remove_default_output(parent_fd, target_name, expected_metadata):
    try:
        directory_fd = os.open(target_name, DIRECTORY_OPEN_FLAGS, dir_fd=parent_fd)
    except OSError as error:
        raise ParityIOError(
            f"unsafe default output directory: {target_name}: {error.strerror}"
        ) from error
    try:
        opened_metadata = os.fstat(directory_fd)
        _require_owned_non_writable_directory(opened_metadata, "default output")
        if not _metadata_matches(expected_metadata, opened_metadata):
            raise ParityIOError(f"default output directory changed before cleanup: {target_name}")
        entries = sorted(os.listdir(directory_fd))
        if entries != sorted(GENERATED_FILES):
            raise ParityIOError(
                "default output directory must contain only manifest-listed generated files: "
                f"{target_name}"
            )
        for name in GENERATED_FILES:
            metadata = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
            if not stat.S_ISREG(metadata.st_mode):
                raise ParityIOError(f"unsafe generated output entry: {target_name}/{name}")
        with os.fdopen(
            os.open("parity-manifest.json", FILE_OPEN_FLAGS, dir_fd=directory_fd),
            encoding="utf-8",
        ) as stream:
            manifest = json.load(stream, object_pairs_hook=_reject_duplicate_keys)
        if manifest.get("generatedFiles") != list(GENERATED_FILES):
            raise ParityIOError(
                f"default output manifest does not own every generated file: {target_name}"
            )
        for name in GENERATED_FILES:
            os.unlink(name, dir_fd=directory_fd)
        current_metadata = _stat_at(parent_fd, target_name)
        if current_metadata is None or not _metadata_matches(expected_metadata, current_metadata):
            raise ParityIOError(f"default output directory changed during cleanup: {target_name}")
        _conditional_remove_empty_directory(parent_fd, target_name, expected_metadata)
    except ParityIOError:
        raise
    except (KeyError, OSError, TypeError, ValueError) as error:
        raise ParityIOError(f"unsafe default output directory: {target_name}: {error}") from error
    finally:
        os.close(directory_fd)


def _create_private_workspace(parent_fd, target_name):
    for _ in range(128):
        wrapper_name = f".{target_name}.staging-{secrets.token_hex(8)}"
        try:
            os.mkdir(wrapper_name, mode=0o700, dir_fd=parent_fd)
        except FileExistsError:
            continue
        wrapper_fd = None
        wrapper_metadata = None
        payload_fd = None
        payload_metadata = None
        try:
            wrapper_fd = os.open(wrapper_name, DIRECTORY_OPEN_FLAGS, dir_fd=parent_fd)
            os.fchmod(wrapper_fd, 0o700)
            wrapper_metadata = _metadata_identity(os.fstat(wrapper_fd))
            current_wrapper = _stat_at(parent_fd, wrapper_name)
            if current_wrapper is None or not _metadata_matches(
                wrapper_metadata,
                current_wrapper,
            ):
                raise ParityIOError("private parity wrapper changed during creation")

            os.mkdir(PAYLOAD_NAME, mode=0o700, dir_fd=wrapper_fd)
            payload_fd = os.open(PAYLOAD_NAME, DIRECTORY_OPEN_FLAGS, dir_fd=wrapper_fd)
            os.fchmod(payload_fd, 0o700)
            payload_metadata = _metadata_identity(os.fstat(payload_fd))
            current_payload = _stat_at(wrapper_fd, PAYLOAD_NAME)
            if current_payload is None or not _metadata_matches(
                payload_metadata,
                current_payload,
            ):
                raise ParityIOError("private parity payload changed during creation")
            return (
                wrapper_name,
                wrapper_fd,
                wrapper_metadata,
                payload_fd,
                payload_metadata,
            )
        except Exception:
            if payload_fd is not None:
                current_payload = _stat_at(wrapper_fd, PAYLOAD_NAME)
                if (
                    payload_metadata is not None
                    and current_payload is not None
                    and _metadata_matches(payload_metadata, os.fstat(payload_fd))
                    and _metadata_matches(payload_metadata, current_payload)
                    and not os.listdir(payload_fd)
                ):
                    _conditional_remove_empty_directory(
                        wrapper_fd,
                        PAYLOAD_NAME,
                        payload_metadata,
                    )
                os.close(payload_fd)
            if wrapper_fd is not None:
                current_wrapper = _stat_at(parent_fd, wrapper_name)
                remove_wrapper = (
                    wrapper_metadata is not None
                    and current_wrapper is not None
                    and _metadata_matches(wrapper_metadata, os.fstat(wrapper_fd))
                    and _metadata_matches(wrapper_metadata, current_wrapper)
                    and not os.listdir(wrapper_fd)
                )
                os.close(wrapper_fd)
                if remove_wrapper:
                    _conditional_remove_empty_directory(
                        parent_fd,
                        wrapper_name,
                        wrapper_metadata,
                    )
            raise
    raise ParityIOError("could not allocate a private parity staging directory")


def _atomic_rename_no_replace(
    source_parent_fd,
    source_name,
    destination_parent_fd,
    target_name,
):
    libc = ctypes.CDLL(None, use_errno=True)
    source_bytes = os.fsencode(source_name)
    target_bytes = os.fsencode(target_name)
    system = platform.system()
    if system == "Darwin":
        try:
            rename = libc.renameatx_np
        except AttributeError as error:
            raise ParityIOError("renameatx_np is unavailable on this Darwin host") from error
        rename.argtypes = (
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_uint,
        )
        rename.restype = ctypes.c_int
        result = rename(
            source_parent_fd,
            source_bytes,
            destination_parent_fd,
            target_bytes,
            0x00000004,
        )
    elif system == "Linux":
        try:
            rename = libc.renameat2
        except AttributeError as error:
            raise ParityIOError("renameat2 is unavailable on this Linux host") from error
        rename.argtypes = (
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_int,
            ctypes.c_char_p,
            ctypes.c_uint,
        )
        rename.restype = ctypes.c_int
        result = rename(
            source_parent_fd,
            source_bytes,
            destination_parent_fd,
            target_bytes,
            1,
        )
    else:
        raise ParityIOError(f"unsupported host operating system for atomic publish: {system}")
    if result != 0:
        error_number = ctypes.get_errno()
        if error_number in (errno.EEXIST, errno.ENOTEMPTY):
            raise ParityIOError(f"output target appeared before atomic publish: {target_name}")
        raise ParityIOError(f"atomic output publish failed: {os.strerror(error_number)}")


def _rename_no_replace(
    source_parent_fd,
    source_name,
    source_fd,
    destination_parent_fd,
    target_name,
    expected_source_metadata,
):
    opened_source_metadata = os.fstat(source_fd)
    source_metadata = _stat_at(source_parent_fd, source_name)
    if (
        not _metadata_matches(expected_source_metadata, opened_source_metadata)
        or source_metadata is None
        or not _metadata_matches(expected_source_metadata, source_metadata)
    ):
        raise ParityIOError("private parity payload changed before atomic publish")
    _atomic_rename_no_replace(
        source_parent_fd,
        source_name,
        destination_parent_fd,
        target_name,
    )


def _remove_quarantined_directory(parent_fd, quarantine_name, expected_metadata):
    quarantined = _stat_at(parent_fd, quarantine_name)
    if quarantined is None or not _metadata_matches(expected_metadata, quarantined):
        raise ParityIOError("quarantined directory changed before final removal")
    system = platform.system()
    if system == "Darwin":
        at_removedir = 0x0080
    elif system == "Linux":
        at_removedir = 0x0200
    else:
        raise ParityIOError(f"unsupported host operating system for directory removal: {system}")
    libc = ctypes.CDLL(None, use_errno=True)
    unlink = libc.unlinkat
    unlink.argtypes = (ctypes.c_int, ctypes.c_char_p, ctypes.c_int)
    unlink.restype = ctypes.c_int
    # unlinkat still resolves the quarantine name. The POSIX owner/mode-bit checks
    # do not make this an inode-conditional delete or inspect ACL permissions.
    if unlink(parent_fd, os.fsencode(quarantine_name), at_removedir) != 0:
        error_number = ctypes.get_errno()
        raise ParityIOError(f"quarantined directory removal failed: {os.strerror(error_number)}")


def _conditional_remove_empty_directory(parent_fd, name, expected_metadata):
    current = _stat_at(parent_fd, name)
    if current is None or not _metadata_matches(expected_metadata, current):
        raise ParityIOError(f"directory changed before quarantine: {name}")
    quarantine_name = f".pine-remove-{secrets.token_hex(16)}"
    _atomic_rename_no_replace(parent_fd, name, parent_fd, quarantine_name)
    quarantined = _stat_at(parent_fd, quarantine_name)
    if quarantined is None or not _metadata_matches(expected_metadata, quarantined):
        if _stat_at(parent_fd, name) is None and quarantined is not None:
            _atomic_rename_no_replace(parent_fd, quarantine_name, parent_fd, name)
        raise ParityIOError(f"directory changed while entering quarantine: {name}")
    _remove_quarantined_directory(parent_fd, quarantine_name, expected_metadata)


class ParityWorkspace:
    def __init__(
        self,
        parent_fd,
        target_name,
        wrapper_name,
        wrapper_fd,
        wrapper_metadata,
        payload_fd,
        payload_metadata,
    ):
        self.parent_fd = parent_fd
        self.target_name = target_name
        self.wrapper_name = wrapper_name
        self.wrapper_fd = wrapper_fd
        self.wrapper_metadata = wrapper_metadata
        self.payload_fd = payload_fd
        self.payload_metadata = payload_metadata
        self.closed = False
        self.published = False
        self.wrapper_removed = False

    @classmethod
    def open(cls, target, repo_root, explicit):
        target = _validate_target_path(target, repo_root)
        try:
            parent_fd = os.open(target.parent, DIRECTORY_OPEN_FLAGS)
        except OSError as error:
            raise ParityIOError(f"could not open output parent directory: {error.strerror}") from error
        try:
            _require_owned_non_writable_directory(os.fstat(parent_fd), "output parent")
            existing = _stat_at(parent_fd, target.name)
            if existing is not None:
                if stat.S_ISLNK(existing.st_mode):
                    raise ParityIOError(f"unsafe output directory symlink: {target.name}")
                if explicit:
                    raise ParityIOError(f"explicit output target must not exist: {target.name}")
                _require_owned_non_writable_directory(existing, "default output")
                _remove_default_output(parent_fd, target.name, _metadata_identity(existing))
            workspace = _create_private_workspace(parent_fd, target.name)
            return cls(parent_fd, target.name, *workspace)
        except Exception:
            os.close(parent_fd)
            raise

    def _require_open(self):
        if self.closed:
            raise ParityIOError("parity workspace is already closed")

    def run(self, command):
        self._require_open()
        if not command:
            raise ParityIOError("parity coordinator requires a command")
        current_directory_fd = os.open(".", DIRECTORY_OPEN_FLAGS)
        environment = os.environ.copy()
        environment["PINE_NATIVE_PROFILE_PARITY_STAGING"] = PAYLOAD_NAME
        try:
            os.fchdir(self.wrapper_fd)
            return subprocess.run(command, env=environment, check=False)
        finally:
            os.fchdir(current_directory_fd)
            os.close(current_directory_fd)

    def publish(self):
        self._require_open()
        if _stat_at(self.parent_fd, self.target_name) is not None:
            raise ParityIOError(f"output target appeared before atomic publish: {self.target_name}")
        _rename_no_replace(
            self.wrapper_fd,
            PAYLOAD_NAME,
            self.payload_fd,
            self.parent_fd,
            self.target_name,
            self.payload_metadata,
        )
        self.published = True
        self._remove_empty_wrapper()

    def _remove_empty_wrapper(self):
        if self.wrapper_removed:
            return
        opened_wrapper = os.fstat(self.wrapper_fd)
        current_wrapper = _stat_at(self.parent_fd, self.wrapper_name)
        if (
            not _metadata_matches(self.wrapper_metadata, opened_wrapper)
            or current_wrapper is None
            or not _metadata_matches(self.wrapper_metadata, current_wrapper)
        ):
            raise ParityIOError("private parity wrapper changed before cleanup")
        if os.listdir(self.wrapper_fd):
            raise ParityIOError("private parity wrapper is not empty after payload cleanup")
        _conditional_remove_empty_directory(
            self.parent_fd,
            self.wrapper_name,
            self.wrapper_metadata,
        )
        self.wrapper_removed = True

    def cleanup(self):
        if self.closed or self.published or self.wrapper_removed:
            return
        opened_payload = os.fstat(self.payload_fd)
        current_payload = _stat_at(self.wrapper_fd, PAYLOAD_NAME)
        if (
            not _metadata_matches(self.payload_metadata, opened_payload)
            or current_payload is None
            or not _metadata_matches(self.payload_metadata, current_payload)
        ):
            raise ParityIOError("private parity payload changed before cleanup")
        for name in os.listdir(self.payload_fd):
            if name not in GENERATED_FILES:
                raise ParityIOError(f"refusing to clean unknown staging entry: {name}")
            metadata = os.stat(name, dir_fd=self.payload_fd, follow_symlinks=False)
            if not stat.S_ISREG(metadata.st_mode):
                raise ParityIOError(f"refusing to clean non-file staging entry: {name}")
            os.unlink(name, dir_fd=self.payload_fd)
        _conditional_remove_empty_directory(
            self.wrapper_fd,
            PAYLOAD_NAME,
            self.payload_metadata,
        )
        self._remove_empty_wrapper()

    def close(self):
        if self.closed:
            return
        try:
            self.cleanup()
        finally:
            os.close(self.payload_fd)
            os.close(self.wrapper_fd)
            os.close(self.parent_fd)
            self.closed = True

    def __enter__(self):
        return self

    def __exit__(self, _error_type, _error, _traceback):
        self.close()


def main(argv=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("operation", choices=("run",))
    parser.add_argument("--target", type=pathlib.Path, required=True)
    parser.add_argument("--repo-root", type=pathlib.Path, required=True)
    parser.add_argument("--explicit", action="store_true")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args(argv)
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    try:
        with ParityWorkspace.open(args.target, args.repo_root, args.explicit) as workspace:
            completed = workspace.run(command)
            if completed.returncode != 0:
                return completed.returncode if 0 < completed.returncode < 256 else 1
            workspace.publish()
    except ParityIOError as error:
        print(error, file=sys.stderr)
        return 2
    print("Native profile encoder parity passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
