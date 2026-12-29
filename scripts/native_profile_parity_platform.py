#!/usr/bin/env python3
"""Host-specific Swift compiler dispatch for the portable parity gate."""

import argparse
import pathlib
import platform
import shutil
import subprocess


class UnsupportedHostError(Exception):
    pass


def swift_compile_command(system, machine, output, sources):
    common = [
        "-D",
        "PINE_NATIVE_PROFILE",
        "-parse-as-library",
        *(str(source) for source in sources),
        "-o",
        str(output),
    ]
    if system == "Darwin":
        return ["xcrun", "--sdk", "macosx", "swiftc", "-target", f"{machine}-apple-macos14.0", *common]
    if system == "Linux":
        return ["swiftc", *common]
    raise UnsupportedHostError(f"unsupported host operating system: {system}")


def compile_swift(output, sources, host_system=None, host_machine=None):
    system = host_system or platform.system()
    machine = host_machine or platform.machine()
    required_tool = "xcrun" if system == "Darwin" else "swiftc"
    if system not in ("Darwin", "Linux"):
        raise UnsupportedHostError(f"unsupported host operating system: {system}")
    if shutil.which(required_tool) is None:
        raise UnsupportedHostError(f"required Swift compiler tool not found on {system}: {required_tool}")
    subprocess.run(
        swift_compile_command(system, machine, output, sources),
        check=True,
    )


def main(argv=None, host_system=None, host_machine=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=pathlib.Path, required=True)
    parser.add_argument("sources", type=pathlib.Path, nargs="+")
    args = parser.parse_args(argv)
    try:
        compile_swift(args.output, args.sources, host_system, host_machine)
    except UnsupportedHostError as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
