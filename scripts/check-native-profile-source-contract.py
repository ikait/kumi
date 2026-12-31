#!/usr/bin/env python3
"""Portable source-level native profile boundary checks."""

import argparse
import itertools
import pathlib
import re
import sys


class ContractFailure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise ContractFailure(message)


def read(root, relative):
    path = root / relative
    require(path.is_file(), f"missing source contract input: {relative}")
    return path.read_text(encoding="utf-8")


def braced_body(source, anchor):
    start = source.find(anchor)
    require(start >= 0, f"missing callback boundary: {anchor}")
    opening = source.find("{", start + len(anchor))
    require(opening >= 0, f"missing callback opening brace: {anchor}")
    depth = 0
    in_string = False
    escaped = False
    for index in range(opening, len(source)):
        character = source[index]
        if in_string:
            if escaped:
                escaped = False
            elif character == "\\":
                escaped = True
            elif character == '"':
                in_string = False
            continue
        if character == '"':
            in_string = True
        elif character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                return source[opening + 1 : index]
    raise ContractFailure(f"unterminated callback boundary: {anchor}")


SWIFT_CONDITION_TOKEN = re.compile(r"\s*(&&|\|\||!|\(|\)|[A-Za-z_][A-Za-z0-9_]*)")


def tokenize_swift_condition(expression):
    tokens = []
    offset = 0
    while offset < len(expression):
        match = SWIFT_CONDITION_TOKEN.match(expression, offset)
        require(match is not None, f"unsupported Swift profile condition: {expression}")
        tokens.append(match.group(1))
        offset = match.end()
    return tokens


class SwiftConditionParser:
    def __init__(self, expression):
        self.expression = expression
        self.tokens = tokenize_swift_condition(expression)
        self.offset = 0

    def parse(self):
        result = self.parse_or()
        require(self.offset == len(self.tokens), f"invalid Swift profile condition: {self.expression}")
        return result

    def peek(self):
        return self.tokens[self.offset] if self.offset < len(self.tokens) else None

    def take(self, expected=None):
        token = self.peek()
        require(token is not None, f"incomplete Swift profile condition: {self.expression}")
        if expected is not None:
            require(token == expected, f"invalid Swift profile condition: {self.expression}")
        self.offset += 1
        return token

    def parse_or(self):
        result = self.parse_and()
        while self.peek() == "||":
            self.take()
            result = ("or", result, self.parse_and())
        return result

    def parse_and(self):
        result = self.parse_not()
        while self.peek() == "&&":
            self.take()
            result = ("and", result, self.parse_not())
        return result

    def parse_not(self):
        if self.peek() == "!":
            self.take()
            return ("not", self.parse_not())
        return self.parse_primary()

    def parse_primary(self):
        if self.peek() == "(":
            self.take()
            result = self.parse_or()
            self.take(")")
            return result
        name = self.take()
        require(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) is not None, f"invalid Swift profile condition: {self.expression}")
        if name == "true":
            return ("constant", True)
        if name == "false":
            return ("constant", False)
        if self.peek() != "(":
            return ("variable", name)
        self.take("(")
        argument = self.take()
        self.take(")")
        if name == "defined":
            return ("variable", argument)
        return ("variable", f"{name}({argument})")


def swift_and(left, right):
    return ("and", left, right)


def swift_or(expressions):
    result = ("constant", False)
    for expression in expressions:
        result = ("or", result, expression)
    return result


def swift_not(expression):
    return ("not", expression)


def swift_condition_variables(expression):
    operation = expression[0]
    if operation == "variable":
        return {expression[1]}
    if operation == "constant":
        return set()
    if operation == "not":
        return swift_condition_variables(expression[1])
    return swift_condition_variables(expression[1]) | swift_condition_variables(expression[2])


def evaluate_swift_condition(expression, values):
    operation = expression[0]
    if operation == "constant":
        return expression[1]
    if operation == "variable":
        return values.get(expression[1], False)
    if operation == "not":
        return not evaluate_swift_condition(expression[1], values)
    if operation == "and":
        return evaluate_swift_condition(expression[1], values) and evaluate_swift_condition(expression[2], values)
    return evaluate_swift_condition(expression[1], values) or evaluate_swift_condition(expression[2], values)


def condition_requires_native_profile(expression):
    variables = sorted(swift_condition_variables(expression) | {"KUMI_NATIVE_PROFILE"})
    for assignments in itertools.product((False, True), repeat=len(variables)):
        values = dict(zip(variables, assignments))
        if evaluate_swift_condition(expression, values) and not values["KUMI_NATIVE_PROFILE"]:
            return False
    return True


def parse_swift_condition(expression):
    return SwiftConditionParser(expression).parse()


def check_ios_profile_scopes(source):
    active_condition = ("constant", True)
    stack = []
    for line_number, line in enumerate(source.splitlines(), 1):
        directive = line.strip()
        if directive.startswith("#if "):
            branch = parse_swift_condition(directive[4:].strip())
            stack.append({"parent": active_condition, "branches": [branch]})
            active_condition = swift_and(stack[-1]["parent"], branch)
            continue
        if directive.startswith("#elseif "):
            require(stack, "unbalanced Swift profile condition")
            frame = stack[-1]
            branch = parse_swift_condition(directive[8:].strip())
            prior = swift_or(frame["branches"])
            active_condition = swift_and(frame["parent"], swift_and(swift_not(prior), branch))
            frame["branches"].append(branch)
            continue
        if directive == "#else":
            require(stack, "unbalanced Swift profile condition")
            frame = stack[-1]
            active_condition = swift_and(frame["parent"], swift_not(swift_or(frame["branches"])))
            continue
        if directive == "#endif":
            require(stack, "unbalanced Swift profile condition")
            active_condition = stack.pop()["parent"]
            continue
        if (
            "KumiNativeProfileClock" in line or "KumiNativeProfileProbe" in line
        ) and not condition_requires_native_profile(active_condition):
            raise ContractFailure(
                f"iOS profile clock escaped KUMI_NATIVE_PROFILE at KumiNativeRendererSample.swift:{line_number}"
            )
    require(not stack, "unbalanced Swift profile condition")


def check_ios_lookup_and_generation(source):
    draw_visible = source.split("    public func drawVisible(", 1)
    require(len(draw_visible) == 2, "missing iOS visible lookup boundary")
    draw_visible = draw_visible[1].split("    public func visibleAccessibilityItems(", 1)[0]
    require(
        draw_visible.count("KumiNativeProfileProbe.recordVisibleLookup(") == 2,
        "iOS visible lookup must record exactly first and retry probes",
    )
    for prefix in ("first", "retry"):
        pattern = re.compile(
            rf"let {prefix}LookupStartNs = KumiNativeProfileClock\.nowNanoseconds\(\)\s+"
            rf"let {prefix}ErrorCode = kumi_visible_chunks_write_records\([\s\S]*?\)\s+"
            rf"let {prefix}LookupEndNs = KumiNativeProfileClock\.nowNanoseconds\(\)\s+"
            rf"KumiNativeProfileProbe\.recordVisibleLookup\(\s*"
            rf"startNs: {prefix}LookupStartNs,\s*endNs: {prefix}LookupEndNs",
        )
        require(pattern.search(draw_visible), f"iOS {prefix} visible lookup probe is not exact")

    extraction = source.split("    private func ensureAccessibilityElementsCurrent()", 1)
    require(len(extraction) == 2, "missing iOS accessibility extraction boundary")
    extraction = extraction[1].split("    private func publishEmptyAccessibilityCache()", 1)[0]
    require(
        extraction.count("profileAccessibilityExtractionGeneration += 1") == 1
        and extraction.count("let profileGeneration = profileAccessibilityExtractionGeneration") == 1
        and extraction.count("generation: profileGeneration") == 2
        and "outcome: .success" in extraction
        and "outcome: .failure(" in extraction,
        "iOS accessibility outcomes are not generation-tagged for success and failure",
    )


def check_callback_encoding(ios_controller, android_controller):
    ios_callback = braced_body(
        ios_controller,
        "fileprivate func displayLinkDidFire(_ link: CADisplayLink)",
    )
    require(
        not any(token in ios_callback for token in ("JSONEncoder", "JSONSerialization", "KumiNativeProfileJSON.encode")),
        "iOS display callback encodes JSON",
    )
    android_callback = braced_body(android_controller, "override fun doFrame(frameTimeNanos: Long)")
    require(
        not any(token in android_callback for token in ("KumiNativeProfileJSON", "JSONObject", "JSONArray", ".toString(")),
        "Android frame callback encodes JSON",
    )


def check_android_standard_probe(source):
    collapsed = re.sub(r'[\s"+]', "", source)
    forbidden = (
        "System.nanoTime",
        "SystemClock.elapsedRealtime",
        "SystemClock.elapsedRealtimeNanos",
        "SystemClock.uptimeMillis",
        "KumiNativeProfileRecorder",
        "KumiNativeProfileController",
    )
    require(
        not any(token in source or token in collapsed for token in forbidden),
        "Android standard probe reads clock or recorder",
    )
    signatures = re.findall(r"^public inline fun.*$", source, re.MULTILINE)
    require(len(signatures) == 12, "Android standard probe signature set changed")
    require(all("= operation()" in line or "= Unit" in line for line in signatures), "Android standard probe is not inline identity")


def check_android_launch(source):
    normalized = re.sub(r"\s+", "", source)
    required = (
        "funstart(activity:Activity,scrollView:KumiNativeScrollView)=Unit",
        "funlayout(activity:Activity,operation:()->Unit)=operation()",
        "funinterrupt(activity:Activity)=Unit",
        "funstop(activity:Activity)=Unit",
    )
    require(
        all(contract in normalized for contract in required)
        and "KumiNativeProfileController" not in normalized
        and "Class.forName" not in normalized,
        "Android standard launch starts profile",
    )


def check_android_atomic_query_pair(controller):
    body = braced_body(controller, "private fun measureAccessibilityPair(nowNs: Long)")
    require(
        body.count("reserveAccessibilityPair(") == 1
        and body.count("commitAccessibilityPair(") == 1
        and body.count("accessibilityItemCountProvider.itemCount()") == 2
        and "firstDurationNs = firstEnd - firstStart" in body
        and "cachedDurationNs = cachedEnd - cachedStart" in body
        and "firstExtractionDelta = afterFirst - before" in body
        and "cachedExtractionDelta = afterCached - afterFirst" in body,
        "Android accessibility queries are not committed as one atomic pair",
    )


def check_android_visible_lookup_probes(source):
    implementation = source.split("template <typename Profile>", 1)
    require(len(implementation) == 2, "missing Android compile-time visible lookup specialization")
    implementation = implementation[1].split(
        'extern "C" JNIEXPORT jint JNICALL\nJava_dev_kumi_sample_KumiNativeRendererSample_drawVisible',
        1,
    )[0]
    require(
        implementation.count("kumi_visible_chunks_write_records(") == 2
        and implementation.count("profile.record(attempt_start_ns, attempt_end_ns - attempt_start_ns)") == 2
        and implementation.count("attempt_start_ns = monotonic_now_ns()") == 2
        and implementation.count("const uint64_t attempt_end_ns = monotonic_now_ns()") == 2
        and implementation.count("if constexpr (Profile::enabled)") == 4,
        "Android visible lookup probes do not exactly wrap first and retry attempts",
    )


def require_all(source, patterns, message):
    missing = [pattern for pattern in patterns if pattern not in source]
    require(not missing, f"{message}: {', '.join(missing)}")


def check_build_marker_and_runner_contract(root, collector):
    plist = read(root, "examples/native/ios/Info.plist")
    xcode_project = read(root, "examples/native/ios/KumiNativeDemo.xcodeproj/project.pbxproj")
    gradle = read(root, "examples/native/android/app/build.gradle.kts")
    ios_environment = read(root, "examples/native/ios/profile/KumiNativeProfileEnvironment.swift")
    android_recorder = read(root, "examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileRecorder.kt")
    android_writer = read(root, "examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileAtomicWriter.kt")
    android_runner = read(root, "scripts/run-android-native-profile.sh")
    parity = read(root, "scripts/check-native-profile-parity.sh")
    parity_io = read(root, "scripts/native_profile_parity_io.py")
    parity_platform = read(root, "scripts/native_profile_parity_platform.py")
    validator = read(root, "scripts/validate-native-profile.py")
    swift_parity_host = read(root, "examples/native/profile/tests/swift/NativeProfileParityHost.swift")
    kotlin_parity_host = read(root, "examples/native/profile/tests/kotlin/NativeProfileParityHost.kt")
    lock_shell = read(root, "scripts/native-profile-lock.sh")
    lock_holder = read(root, "scripts/native_profile_lock.py")

    require_all(
        plist,
        ("KumiGitRevision", "KumiGitTreeState", "KumiFixtureSHA256", "KumiProfileHarnessVersion", "KumiBuildConfiguration"),
        "iOS build provenance keys are incomplete",
    )
    require_all(
        xcode_project,
        ("SWIFT_ACTIVE_COMPILATION_CONDITIONS = \"$(inherited) KUMI_NATIVE_PROFILE\"", "EXCLUDED_SOURCE_FILE_NAMES"),
        "iOS compile-time profile boundary is incomplete",
    )
    require_all(
        gradle,
        ("create(\"standard\")", "create(\"profile\")", "-DKUMI_NATIVE_PROFILE=1", "kumiGitRevision", "kumiGitTreeState", "kumiFixtureSha256", "kumiProfileHarnessVersion"),
        "Android profile source/build provenance boundary is incomplete",
    )
    marker_order = ("runId=", "profile=", "status=", "errorStage=", "path=")
    marker_bodies = (
        (braced_body(ios_environment, "public static func line("), "iOS"),
        (
            android_recorder.split("    fun marker(", 1)[1].split(
                "    private fun percentEncode", 1
            )[0],
            "Android",
        ),
    )
    for source, platform in marker_bodies:
        positions = [source.find(key) for key in marker_order]
        require(all(position >= 0 for position in positions) and positions == sorted(positions), f"{platform} marker keys are missing or out of order")
    collector_flags = (
        "--timed-out",
        "--marker-present",
        "--marker-status",
        "--copy-succeeded",
        "--result",
        "--schema",
        "--expected-run-id",
        "--expected-fixture-sha",
        "--expected-platform",
        "--marker-run-id",
        "--expected-marker-path",
    )
    require(android_runner.count("resolve_collector_outcome") == 3, "Android runner does not resolve both result-available and unavailable outcomes")
    for source, platform in ((android_runner, "Android"),):
        require_all(source, ("native_profile_collector.py",) + collector_flags, f"{platform} runner does not expose complete evidence to the shared collector")
        require("json.loads" not in source, f"{platform} runner parses result JSON outside the shared collector")
        require("validate-native-profile.py" not in source, f"{platform} runner validates results outside the shared collector")
    require_all(
        android_runner,
        (
            "except subprocess.TimeoutExpired:",
            "raise SystemExit(124)",
            "COLLECTION_TIMEOUT_SECONDS=$(( (WARMUP_MS + MEASURE_MS) / 1000 + 20 ))",
            'run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" shell pidof "${PACKAGE}"',
            'run_bounded "${ADB_TIMEOUT_SECONDS}" "${ADB[@]}" exec-out run-as "${PACKAGE}" cat "${FIXED_RESULT}"',
            'mv "${RESULT_PATH}.partial" "${RESULT_PATH}"',
            "verify_build_provenance",
            "BUILD_INPUT_HASH",
            "FIXTURE_INPUT_HASH",
            "--expected-build-configuration profileDebug",
            "--expected-platform android",
        ),
        "Android runner timeout/copy/provenance contract changed",
    )
    require_all(
        lock_shell,
        (
            "native_profile_lock.py",
            "KUMI_NATIVE_PROFILE_LOCK_HOLDER_PID",
            'kill -USR1 "${KUMI_NATIVE_PROFILE_LOCK_HOLDER_PID}"',
            'wait "${KUMI_NATIVE_PROFILE_LOCK_HOLDER_PID}"',
            "kumi_assert_native_profile_lock_held()",
            'ps -p "${KUMI_NATIVE_PROFILE_LOCK_HOLDER_PID}" -o stat=',
        ),
        "native profile lock holder lifecycle contract changed",
    )
    require("exec 9" not in lock_shell, "native profile lock descriptor escaped into the runner shell")
    require_all(
        lock_holder,
        (
            "os.O_NOFOLLOW",
            "os.O_CLOEXEC",
            "stat.S_ISREG",
            "os.geteuid()",
            "stat.S_IMODE(path_stat.st_mode) != 0o700",
            "stat.S_IMODE(file_stat.st_mode) != 0o600",
            "os.getppid() != parent_pid",
            "fcntl.LOCK_EX | fcntl.LOCK_NB",
            "signal.signal(signal.SIGINT, signal.SIG_IGN)",
            "signal.signal(signal.SIGTERM, signal.SIG_IGN)",
            "signal.signal(signal.SIGUSR1, request_release)",
        ),
        "native profile safe lock-file contract changed",
    )
    require_all(
        android_runner,
        (
            "! kumi_assert_native_profile_lock_held",
            "kumi_assert_native_profile_lock_held\nAPP_OWNED=1",
            "kumi_assert_native_profile_lock_held\nCOLLECTION_TIMEOUT_SECONDS=",
            "kumi_assert_native_profile_lock_held\nprintf 'RESULT_PATH=%s",
        ),
        "Android runner lock-liveness boundary changed",
    )
    require_all(
        collector,
        FAILURE_PRIORITY_PATTERNS + (
            "class ResultExpectations",
            "def inspect_result(",
            "validator.load_json",
            "validator.validate_schema",
            "validator.validate_semantics",
            "_identity_failures",
        ),
        "shared collector classification contract changed",
    )
    require_all(
        validator,
        ("object_pairs_hook=reject_duplicate_keys", "parse_constant=reject_constant"),
        "shared strict JSON loader changed",
    )
    require_all(
        parity,
        (
            "native_profile_parity_io.py",
            "native_profile_parity_platform.py",
            "KUMI_NATIVE_PROFILE_PARITY_STAGING",
            '"${STAGING_DIR}"',
            "KumiNativeProfileAtomicWriter.kt",
            '"generatedFiles"',
            '"${SWIFT_HOST}"',
            '"${KOTLIN_HOST}"',
            "if normalize(swift) != normalize(kotlin):",
        ),
        "cross-platform parity output safety or harness selection changed",
    )
    require('rm -rf "${OUTPUT_DIR}"' not in parity, "parity checker recursively deletes its output directory")
    require("assert normalize(" not in parity, "parity comparison disappears under optimized Python")
    require_all(
        parity_io,
        (
            "explicit output target must not exist",
            "os.open(target.parent, DIRECTORY_OPEN_FLAGS)",
            '_require_owned_non_writable_directory(os.fstat(parent_fd), "output parent")',
            "metadata.st_uid != os.geteuid()",
            "metadata.st_mode & 0o022",
            "owned by the effective UID and have no POSIX group/world write bits",
            "Principals granted write access through ACLs or other mechanisms outside POSIX mode bits are outside this threat model",
            "unlinkat remains name-resolving",
            "processes running under the same effective UID are outside this threat model",
            'getattr(os, "O_DIRECTORY", 0)',
            'getattr(os, "O_NOFOLLOW", 0)',
            "os.mkdir(wrapper_name, mode=0o700, dir_fd=parent_fd)",
            "os.fchmod(wrapper_fd, 0o700)",
            "os.mkdir(PAYLOAD_NAME, mode=0o700, dir_fd=wrapper_fd)",
            'PAYLOAD_NAME = "payload"',
            'environment["KUMI_NATIVE_PROFILE_PARITY_STAGING"] = PAYLOAD_NAME',
            "os.fchdir(self.wrapper_fd)",
            "metadata.st_dev, metadata.st_ino, metadata.st_mode",
            "hmac.compare_digest(",
            "_metadata_matches(expected_metadata, opened_metadata)",
            "_metadata_matches(self.payload_metadata, opened_payload)",
            "renameatx_np",
            "renameat2",
            "source_parent_fd",
            "opened_source_metadata = os.fstat(source_fd)",
            "destination_parent_fd",
            "_conditional_remove_empty_directory(",
            'quarantine_name = f".kumi-remove-{secrets.token_hex(16)}"',
            "_remove_quarantined_directory(parent_fd, quarantine_name, expected_metadata)",
            'system == "Darwin"',
            'system == "Linux"',
            "unlink = libc.unlinkat",
            "self.wrapper_fd,\n            PAYLOAD_NAME,\n            self.payload_metadata",
            "self._remove_empty_wrapper()",
            "GENERATED_FILES",
        ),
        "parity staging or no-clobber publish boundary changed",
    )
    require(
        parity_io.count("os.rmdir(") == 0,
        "parity cleanup bypasses conditional quarantine removal",
    )
    require(
        "protects against other users" not in parity_io,
        "parity cleanup threat model overstates POSIX mode-bit protection",
    )
    require_all(
        parity_platform,
        (
            'system == "Darwin"',
            'system == "Linux"',
            '"xcrun", "--sdk", "macosx", "swiftc"',
            'f"{machine}-apple-macos14.0"',
            '"swiftc", *common',
            "unsupported host operating system",
        ),
        "portable Swift compiler dispatch changed",
    )
    require_all(
        swift_parity_host,
        (
            "KumiNativeProfileResult()",
            "KumiNativeProfileConfiguration.validated(",
            "KumiNativeProfileResultWriter.write(",
        ),
        "Swift parity host bypasses the production contract path",
    )
    require_all(
        kotlin_parity_host,
        (
            "KumiNativeProfileConfiguration.validated(",
            "KumiNativeProfileJSON.createValidated(",
            "KumiNativeProfileJSON.encodeValidated(",
            "KumiNativeProfileAtomicWriter.writeAtomically(",
            "Files.move(",
            "ATOMIC_MOVE",
            "REPLACE_EXISTING",
        ),
        "Kotlin parity host bypasses the production contract path",
    )
    require_all(
        android_writer,
        ("object KumiNativeProfileAtomicWriter", "writeAndSync", "operations.replace(temporary, target)"),
        "Android host-compatible atomic writer boundary changed",
    )
    require(
        "KumiNativeProfileAtomicWriter.writeAtomically(filesDir, OUTPUT_NAME, bytes, androidOperations)" in android_recorder,
        "Android profile output bypasses the shared atomic writer boundary",
    )
    for source, platform in ((swift_parity_host, "Swift"), (kotlin_parity_host, "Kotlin")):
        require("passing-scroll.json" not in source, f"{platform} parity host decodes a checked-in fixture")


FAILURE_PRIORITY_PATTERNS = (
    '"process_exit"',
    '"timeout"',
    '"marker_missing"',
    '"marker_reported"',
    '"copy"',
    '"malformed_json"',
    '"schema_mismatch"',
    '"provenance_mismatch"',
)


def check(root, source_only=False):
    collector = read(root, "scripts/native_profile_collector.py")
    ios_sample = read(root, "examples/native/ios/KumiNativeRendererSample.swift")
    ios_controller = read(root, "examples/native/ios/profile/KumiNativeProfileController.swift")
    android_probe = read(root, "examples/native/android/app/src/standard/java/dev/kumi/sample/KumiNativeProfileProbe.kt")
    android_launch = read(root, "examples/native/android/app/src/standard/java/dev/kumi/sample/KumiNativeProfileLaunch.kt")
    android_controller = read(root, "examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileController.kt")
    android_bridge = read(root, "examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp")
    check_ios_profile_scopes(ios_sample)
    check_ios_lookup_and_generation(ios_sample)
    check_android_standard_probe(android_probe)
    check_android_launch(android_launch)
    check_callback_encoding(ios_controller, android_controller)
    check_android_atomic_query_pair(android_controller)
    check_android_visible_lookup_probes(android_bridge)
    if not source_only:
        check_build_marker_and_runner_contract(root, collector)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parents[1])
    parser.add_argument("--source-only", action="store_true")
    args = parser.parse_args()
    try:
        check(args.root.resolve(), source_only=args.source_only)
    except ContractFailure as error:
        print(error, file=sys.stderr)
        return 1
    print("Native profile source contracts passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
