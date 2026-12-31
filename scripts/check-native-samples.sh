#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
"${ROOT_DIR}/scripts/check-native-utf8.sh"
"${ROOT_DIR}/scripts/test-native-action-metric-parsing.sh"
python3 "${ROOT_DIR}/scripts/check-native-profile-source-contract.py" --root "${ROOT_DIR}"
FFI_HEADER="$ROOT_DIR/crates/kumi-ffi/include/kumi_ffi.h"
IOS_SAMPLE="$ROOT_DIR/examples/native/ios/KumiNativeRendererSample.swift"
IOS_APP_SAMPLE="$ROOT_DIR/examples/native/ios/KumiNativeDemoViewController.swift"
IOS_APP_DELEGATE="$ROOT_DIR/examples/native/ios/KumiNativeDemoAppDelegate.swift"
IOS_INFO_PLIST="$ROOT_DIR/examples/native/ios/Info.plist"
IOS_XCCONFIG="$ROOT_DIR/examples/native/ios/KumiNativeDemo.xcconfig"
IOS_USAGE_SMOKE="$ROOT_DIR/examples/native/ios/KumiNativeRendererUsageSmoke.swift"
IOS_USAGE_SMOKE_TESTS="$ROOT_DIR/examples/native/ios/KumiNativeRendererUsageSmokeTests.swift"
IOS_GOLDEN_CAPTURE="$ROOT_DIR/examples/native/ios/KumiNativeGoldenCapture.swift"
IOS_PROFILE_CONTROLLER="$ROOT_DIR/examples/native/ios/profile/KumiNativeProfileController.swift"
IOS_PROFILE_CONTRACT="$ROOT_DIR/examples/native/ios/profile/KumiNativeProfileContract.swift"
ANDROID_RENDERER="$ROOT_DIR/examples/native/android/app/src/standard/java/dev/kumi/sample/KumiNativeRendererSample.kt"
ANDROID_PROFILE_RENDERER="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeRendererSample.kt"
ANDROID_PROFILE_VALIDATOR="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileSemanticValidator.kt"
ANDROID_ACTIVITY="$ROOT_DIR/examples/native/android/app/src/main/java/dev/kumi/sample/KumiNativeDemoActivity.kt"
ANDROID_MANIFEST="$ROOT_DIR/examples/native/android/app/src/main/AndroidManifest.xml"
ANDROID_SETTINGS_GRADLE="$ROOT_DIR/examples/native/android/settings.gradle.kts"
ANDROID_GRADLE_PROPERTIES="$ROOT_DIR/examples/native/android/gradle.properties"
ANDROID_ROOT_GRADLE="$ROOT_DIR/examples/native/android/build.gradle.kts"
ANDROID_APP_GRADLE="$ROOT_DIR/examples/native/android/app/build.gradle.kts"
ANDROID_USAGE_SMOKE="$ROOT_DIR/examples/native/android/app/src/main/java/dev/kumi/sample/KumiNativeRendererUsageSmoke.kt"
ANDROID_USAGE_SMOKE_TESTS="$ROOT_DIR/examples/native/android/app/src/androidTest/java/dev/kumi/sample/KumiNativeRendererUsageSmokeTest.kt"
ANDROID_GOLDEN_TESTS="$ROOT_DIR/examples/native/android/app/src/androidTest/java/dev/kumi/sample/KumiNativeGoldenTest.kt"
ANDROID_VIEW="$ROOT_DIR/examples/native/android/app/src/standard/java/dev/kumi/sample/KumiNativeTextView.kt"
ANDROID_VERTICAL_LAYOUT="$ROOT_DIR/examples/native/android/app/src/main/java/dev/kumi/sample/KumiVerticalTextLayout.kt"
ANDROID_SCROLL_VIEW="$ROOT_DIR/examples/native/android/app/src/main/java/dev/kumi/sample/KumiNativeScrollView.kt"
ANDROID_STANDARD_PROFILE_PROBE="$ROOT_DIR/examples/native/android/app/src/standard/java/dev/kumi/sample/KumiNativeProfileProbe.kt"
ANDROID_PROFILE_PROBE="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileProbe.kt"
ANDROID_PROFILE_CONTRACT="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileContract.kt"
ANDROID_PROFILE_RECORDER="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileRecorder.kt"
ANDROID_PROFILE_ATOMIC_WRITER="$ROOT_DIR/examples/native/android/app/src/profile/java/dev/kumi/sample/KumiNativeProfileAtomicWriter.kt"
ANDROID_PROFILE_TEST="$ROOT_DIR/examples/native/android/app/src/androidTestProfile/java/dev/kumi/sample/KumiNativeProfileTest.kt"
ANDROID_PROFILE_CHECK="$ROOT_DIR/scripts/check-android-native-profile.sh"
ANDROID_ACTION="$ROOT_DIR/examples/native/android/app/src/main/java/dev/kumi/sample/KumiNativeAction.kt"
ANDROID_UTF8="$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_utf8.h"
NATIVE_ACTION_BUDGET="$ROOT_DIR/scripts/check-native-action-budget.sh"
DESIGN_DECISIONS="$ROOT_DIR/docs/design-decisions.md"
NATIVE_FFI_DOC="$ROOT_DIR/docs/native-ffi-builds.md"
PERFORMANCE_DOC="$ROOT_DIR/docs/performance-benchmark.md"
NATIVE_README="$ROOT_DIR/examples/native/README.md"

require_pattern() {
  local pattern="$1"
  local file="$2"
  if ! grep -Fq -- "$pattern" "$file"; then
    echo "missing pattern '$pattern' in $file" >&2
    exit 1
  fi
}

require_file() {
  local file="$1"
  if [[ ! -f "$file" ]]; then
    echo "missing file $file" >&2
    exit 1
  fi
}

require_pattern_absent_between() {
  local forbidden_pattern="$1"
  local start_pattern="$2"
  local end_pattern="$3"
  local file="$4"

  if awk -v forbidden="$forbidden_pattern" -v start="$start_pattern" -v end="$end_pattern" '
    index($0, start) { found_start = 1; checking = 1 }
    checking && index($0, forbidden) { found = 1 }
    checking && index($0, end) { found_end = 1; checking = 0 }
    END { exit found || !found_start || !found_end ? 0 : 1 }
  ' "$file"; then
    echo "unexpected pattern '$forbidden_pattern' or missing boundary between '$start_pattern' and '$end_pattern' in $file" >&2
    exit 1
  fi
}

python3 - "${IOS_SAMPLE}" "${ANDROID_RENDERER}" <<'PY'
import pathlib
import re
import sys


def fixture(source, declaration):
    match = re.search(
        declaration + r'\s*=\s*"""\s*(<html>.*?</html>)\s*"""',
        source,
        re.DOTALL,
    )
    if match is None:
        raise SystemExit(f"missing vertical XHTML fixture: {declaration}")
    return match.group(1)


ios = fixture(
    pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"),
    r"public static let verticalXhtmlFixture",
)
android = fixture(
    pathlib.Path(sys.argv[2]).read_text(encoding="utf-8"),
    r"const val verticalXhtmlFixture",
)
if ios != android:
    raise SystemExit("iOS and Android vertical XHTML fixtures differ")
PY

header_abi_version="$(sed -n 's/^#define KUMI_FFI_ABI_VERSION //p' "$FFI_HEADER")"
if [[ -z "$header_abi_version" ]]; then
  echo "missing KUMI_FFI_ABI_VERSION in $FFI_HEADER" >&2
  exit 1
fi
if [[ "$header_abi_version" != "12" ]]; then
  echo "native renderer requires ABI 12, found ABI $header_abi_version" >&2
  exit 1
fi

python3 - "$FFI_HEADER" <<'PY'
import pathlib
import re
import sys


source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")


class ContractError(ValueError):
    pass


def fields(header_source, struct_name):
    match = re.search(
        rf"typedef struct {struct_name} \{{(?P<body>.*?)\}} {struct_name};",
        header_source,
        re.DOTALL,
    )
    if match is None:
        raise ContractError(f"missing {struct_name}")
    return [
        re.sub(r"\s+", " ", line.strip()).removesuffix(";")
        for line in match.group("body").splitlines()
        if line.strip()
    ]


expected_fields = {
    "KumiAccessibilityRecord": [
        "uint32_t chunk_id",
        "uint32_t section_id",
        "uint32_t range_index",
        "uint32_t rect_index",
        "uint32_t role",
        "uint32_t source_start",
        "uint32_t source_end",
        "float x",
        "float y",
        "float width",
        "float height",
        "size_t label_offset",
        "size_t label_len",
        "uint64_t action_id",
        "uint32_t action_kind",
        "size_t action_offset",
        "size_t action_len",
    ],
    "KumiAccessibilityLayout": [
        "KumiAccessibilityRecord *records",
        "size_t len",
        "uint8_t *label_ptr",
        "size_t label_len",
        "uint32_t error_code",
        "uint8_t *action_ptr",
        "size_t action_len",
    ],
    "KumiHitRegionRecord": [
        "uint32_t chunk_id",
        "uint32_t section_id",
        "uint32_t region_index",
        "uint32_t rect_index",
        "uint32_t kind",
        "uint32_t source_start",
        "uint32_t source_end",
        "float x",
        "float y",
        "float width",
        "float height",
        "uint64_t action_id",
        "uint32_t action_kind",
        "size_t action_offset",
        "size_t action_len",
    ],
    "KumiHitRegionLayout": [
        "KumiHitRegionRecord *records",
        "size_t len",
        "uint32_t error_code",
        "uint8_t *action_ptr",
        "size_t action_len",
    ],
}


def validate_struct_fields(header_source):
    for struct_name, expected in expected_fields.items():
        actual = fields(header_source, struct_name)
        if actual != expected:
            raise ContractError(
                f"{struct_name} fields differ: expected {expected!r}, got {actual!r}"
            )


try:
    validate_struct_fields(source)
except ContractError as error:
    raise SystemExit(str(error)) from error

mutation_marker = "uint64_t action_id;"
if mutation_marker not in source:
    raise SystemExit("negative ABI fixture could not find action_id field")
mutated_source = source.replace(mutation_marker, "uint32_t action_id;", 1)
try:
    validate_struct_fields(mutated_source)
except ContractError:
    pass
else:
    raise SystemExit("negative ABI field mutation was accepted")
PY

for contract_file in \
  "$ANDROID_ACTION" \
  "$ANDROID_UTF8" \
  "$NATIVE_ACTION_BUDGET" \
  "$DESIGN_DECISIONS" \
  "$NATIVE_FFI_DOC" \
  "$PERFORMANCE_DOC" \
  "$NATIVE_README"; do
  require_file "$contract_file"
done

python3 - "$PERFORMANCE_DOC" <<'PY'
import pathlib
import re
import shlex
import sys


class ContractError(ValueError):
    pass


def shell_blocks(markdown):
    return re.findall(
        r"^```(?:sh|bash|shell)\s*\n(?P<body>.*?)^```\s*$",
        markdown,
        re.DOTALL | re.MULTILINE,
    )


def validate_profile_commands(markdown, path):
    command_count = 0
    for block in shell_blocks(markdown):
        normalized = re.sub(r"\\[ \t]*\n", " ", block)
        for line in normalized.splitlines():
            if "scripts/validate-native-profile.py" not in line:
                continue
            command_count += 1
            try:
                arguments = shlex.split(line)
            except ValueError as error:
                raise ContractError(
                    f"malformed native profile command in {path}: {line!r}"
                ) from error
            abi_positions = [
                index for index, argument in enumerate(arguments) if argument == "--abi"
            ]
            if len(abi_positions) != 1:
                raise ContractError(
                    f"native profile command must contain one --abi in {path}: {line!r}"
                )
            abi_position = abi_positions[0]
            if abi_position + 1 >= len(arguments) or arguments[abi_position + 1] != "12":
                raise ContractError(
                    f"native profile command must use --abi 12 in {path}: {line!r}"
                )
    if command_count == 0:
        raise ContractError(f"missing native profile validation command in {path}")


for argument in sys.argv[1:]:
    document_path = pathlib.Path(argument)
    try:
        validate_profile_commands(document_path.read_text(encoding="utf-8"), document_path)
    except ContractError as error:
        raise SystemExit(str(error)) from error

historical_fixture = """ABI 7 was the historical profile contract.

```sh
python3 scripts/validate-native-profile.py RESULT.json \\
  --profile scroll \\
  --abi 12
```
"""
try:
    validate_profile_commands(historical_fixture, "historical-discussion-fixture")
except ContractError as error:
    raise SystemExit(
        f"historical ABI discussion was incorrectly rejected: {error}"
    ) from error

stale_command_fixture = historical_fixture.replace("--abi 12", "--abi 7")
try:
    validate_profile_commands(stale_command_fixture, "stale-command-fixture")
except ContractError:
    pass
else:
    raise SystemExit("negative stale ABI command mutation was accepted")
PY

require_pattern 'case link(target: String)' "$IOS_SAMPLE"
require_pattern 'case note(id: String)' "$IOS_SAMPLE"
require_pattern 'public var onAction: ((KumiNativeAction) -> Bool)?' "$IOS_SAMPLE"
require_pattern 'private final class KumiActionAccessibilityElement' "$IOS_SAMPLE"
require_pattern 'let generation: UInt64' "$IOS_SAMPLE"
require_pattern 'override func accessibilityActivate() -> Bool' "$IOS_SAMPLE"
require_pattern 'data class Link(val target: String)' "$ANDROID_ACTION"
require_pattern 'data class Note(val id: String)' "$ANDROID_ACTION"
require_pattern 'var onAction: ((NativeAction) -> Boolean)? = null' "$ANDROID_VIEW"
require_pattern 'internal class PositiveVirtualIdAllocator' "$ANDROID_VIEW"
require_pattern 'Int.MAX_VALUE' "$ANDROID_VIEW"
require_pattern 'accessibilityVirtualIdAllocator.commit(reservedVirtualIds)' "$ANDROID_VIEW"
require_pattern 'AccessibilityNodeInfo.ACTION_CLICK' "$ANDROID_VIEW"
require_pattern 'inline std::optional<std::u16string> decode_utf8' "$ANDROID_UTF8"
require_pattern 'first >= 0xF0U && first <= 0xF4U' "$ANDROID_UTF8"
require_pattern 'MAX_NATIVE_ACTION_P95_MS' "$NATIVE_ACTION_BUDGET"
require_pattern 'EXPECTED_SEMANTIC_ACTION_COUNT' "$NATIVE_ACTION_BUDGET"
require_pattern '### リンクの内容は一度だけ保存する' "$DESIGN_DECISIONS"
require_pattern "\`KumiAccessibilityRecord\` の項目は、次の順に並ぶ" "$NATIVE_FFI_DOC"
require_pattern "\`onAction\`" "$NATIVE_README"

require_pattern "kumi_layout_native_with_shaper" "$IOS_SAMPLE"
require_pattern "kumi_visible_chunks_write_records" "$IOS_SAMPLE"
require_pattern "layoutSource" "$IOS_SAMPLE"
require_pattern "layoutXhtml" "$IOS_SAMPLE"
require_pattern "validateAbiVersion" "$IOS_SAMPLE"
require_pattern "kumi_ffi_abi_version" "$IOS_SAMPLE"
require_pattern "KUMI_FFI_ABI_VERSION" "$IOS_SAMPLE"
require_pattern "abiVersionMismatch" "$IOS_SAMPLE"
require_pattern "abi == $header_abi_version" "$IOS_PROFILE_CONTROLLER"
require_pattern "build.ffiAbiVersion == $header_abi_version" "$IOS_PROFILE_CONTRACT"
require_pattern "KumiNativeRecordingDrawSink" "$IOS_SAMPLE"
require_pattern "KumiNativeFixtureSmokeResult" "$IOS_SAMPLE"
require_pattern "KumiNativeScrollSmokeResult" "$IOS_SAMPLE"
require_pattern "contentHeight" "$IOS_SAMPLE"
require_pattern "hasScrollableContent" "$IOS_SAMPLE"
require_pattern "lastViewportY" "$IOS_SAMPLE"
require_pattern "hasFullScrollRange" "$IOS_SAMPLE"
require_pattern "visibleFrameCount" "$IOS_SAMPLE"
require_pattern "visibleChunkFrameCount" "$IOS_SAMPLE"
require_pattern "visibleChunkCount" "$IOS_SAMPLE"
require_pattern "layoutPassCount" "$IOS_SAMPLE"
require_pattern "drawVisibleCallCount" "$IOS_SAMPLE"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$IOS_SAMPLE"
require_pattern "hasMultiFrameVisibleChunks" "$IOS_SAMPLE"
require_pattern "visibleBufferResizeCount" "$IOS_SAMPLE"
require_pattern "hasStableVisibleBuffer" "$IOS_SAMPLE"
require_pattern "visibleChunkIndexSpan" "$IOS_SAMPLE"
require_pattern "hasScrolledVisibleChunkRange" "$IOS_SAMPLE"
require_pattern "drawEventYSpan" "$IOS_SAMPLE"
require_pattern "hasScrolledDrawEventRange" "$IOS_SAMPLE"
require_pattern "visiblePayloadSliceCount" "$IOS_SAMPLE"
require_pattern "visiblePayloadSliceFrameCount" "$IOS_SAMPLE"
require_pattern "hasVisibleChunkPayloadSlices" "$IOS_SAMPLE"
require_pattern "visiblePayloadSourceMismatchCount" "$IOS_SAMPLE"
require_pattern "hasVisiblePayloadSourceMapping" "$IOS_SAMPLE"
require_pattern "textRunFrameCount" "$IOS_SAMPLE"
require_pattern "rubyFrameCount" "$IOS_SAMPLE"
require_pattern "inlineAtomFrameCount" "$IOS_SAMPLE"
require_pattern "hasMultiFrameVisiblePayloads" "$IOS_SAMPLE"
require_pattern "hasMultiFrameFixturePayloads" "$IOS_SAMPLE"
require_pattern "layoutFreed" "$IOS_SAMPLE"
require_pattern "hasExpectedFixtureTexts" "$IOS_SAMPLE"
require_pattern "hasExpectedFixtureGeometry" "$IOS_SAMPLE"
require_pattern "hasExpectedFixtureStyles" "$IOS_SAMPLE"
require_pattern "hasExpectedFixtureSourceMapping" "$IOS_SAMPLE"
require_pattern "hostShapeRunCount" "$IOS_SAMPLE"
require_pattern "hasHostShaperCallbacks" "$IOS_SAMPLE"
require_pattern "sectionId" "$IOS_SAMPLE"
require_pattern "chunkId" "$IOS_SAMPLE"
require_pattern "record.section_id" "$IOS_SAMPLE"
require_pattern "record.chunk_id" "$IOS_SAMPLE"
require_pattern "hasPositiveTextRunGeometry" "$IOS_SAMPLE"
require_pattern "hasPositiveRubyGeometry" "$IOS_SAMPLE"
require_pattern "hasPositiveInlineAtomGeometry" "$IOS_SAMPLE"
require_pattern "hasPositiveImageGeometry" "$IOS_SAMPLE"
require_pattern "KumiDrawImage" "$IOS_SAMPLE"
require_pattern "KumiNativeImageProvider" "$IOS_SAMPLE"
require_pattern "payload.image_len" "$IOS_SAMPLE"
require_pattern "containsTextRun" "$IOS_SAMPLE"
require_pattern "containsRuby" "$IOS_SAMPLE"
require_pattern "containsInlineAtom" "$IOS_SAMPLE"
require_pattern "sampleXhtmlFixture" "$IOS_SAMPLE"
require_pattern "longXhtmlFixture" "$IOS_SAMPLE"
require_pattern "recordVisibleXhtmlFixture" "$IOS_SAMPLE"
require_pattern "smokeScrollingXhtmlFixture" "$IOS_SAMPLE"
require_pattern "hasExpectedFixturePayloads" "$IOS_SAMPLE"
require_pattern "layoutFreed" "$IOS_USAGE_SMOKE"
require_pattern "hasExpectedFixtureTexts" "$IOS_USAGE_SMOKE"
require_pattern "hasExpectedFixtureGeometry" "$IOS_USAGE_SMOKE"
require_pattern "hasExpectedFixtureStyles" "$IOS_USAGE_SMOKE"
require_pattern "hasExpectedFixtureSourceMapping" "$IOS_USAGE_SMOKE"
require_pattern "hasHostShaperCallbacks" "$IOS_USAGE_SMOKE"
require_pattern "KumiNativeScrollView" "$IOS_SAMPLE"
require_pattern "appliesViewportTranslation" "$IOS_SAMPLE"
require_pattern "context.clip(to:" "$IOS_SAMPLE"
require_pattern "backgroundColor = .white" "$IOS_SAMPLE"
require_pattern "KumiNativeVerticalText" "$IOS_SAMPLE"
require_pattern "kCTVerticalFormsAttributeName" "$IOS_SAMPLE"
require_pattern "kumi_vertical_segments" "$IOS_SAMPLE"
require_pattern "kumi_vertical_positions" "$IOS_SAMPLE"
require_pattern "verticalTextLayoutCache" "$IOS_SAMPLE"
require_pattern "KUMI_INLINE_ATOM_TATE_CHU_YOKO" "$IOS_SAMPLE"
require_pattern "verticalXhtmlFixture" "$IOS_SAMPLE"
require_pattern "recordVisibleVerticalXhtmlFixture" "$IOS_SAMPLE"
require_pattern "KumiNativeAccessibilityItem" "$IOS_SAMPLE"
require_pattern "visibleAccessibilityItems" "$IOS_SAMPLE"
require_pattern "public let recordIndex: Int" "$IOS_SAMPLE"
require_pattern "accessibilityExtractionAttemptCount" "$IOS_SAMPLE"
require_pattern "invalidateAccessibilityElements" "$IOS_SAMPLE"
require_pattern "ensureAccessibilityElementsCurrent" "$IOS_SAMPLE"
require_pattern "payload.accessibility_len" "$IOS_SAMPLE"
require_pattern "UIAccessibilityElement" "$IOS_SAMPLE"
require_pattern "accessibilityFrameInContainerSpace" "$IOS_SAMPLE"
require_pattern "override func accessibilityElementCount()" "$IOS_SAMPLE"
require_pattern "override func accessibilityElement(at index: Int)" "$IOS_SAMPLE"
require_pattern "override func index(ofAccessibilityElement element: Any)" "$IOS_SAMPLE"
for forbidden in "visibleAccessibilityItems(" "ensureAccessibilityElementsCurrent(" "nativeAccessibilityItems" "accessibilityItemsExtractor"; do
  require_pattern_absent_between "$forbidden" "public var viewportOrigin:" "private let renderer" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "public func relayout()" "public override var intrinsicContentSize" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "public override func layoutSubviews()" "public override func draw(_ rect: CGRect)" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "public override func draw(_ rect: CGRect)" "public func drawTextRun" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "public func scrollViewDidScroll" "private func configure()" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "private func updateVisibleViewport()" "#endif" "$IOS_SAMPLE"
done
for forbidden in "actionQuery(" "visibleAccessibilityItems(" "ensureAccessibilityElementsCurrent(" "strictString(" "decodeLayout("; do
  require_pattern_absent_between "$forbidden" "public override func draw(_ rect: CGRect)" "public func drawTextRun" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "public func scrollViewDidScroll" "private func configure()" "$IOS_SAMPLE"
  require_pattern_absent_between "$forbidden" "private func updateVisibleViewport()" "#endif" "$IOS_SAMPLE"
done
require_file "$IOS_GOLDEN_CAPTURE"
require_pattern "KumiNativeGoldenDiffResult" "$IOS_GOLDEN_CAPTURE"
require_pattern "UIGraphicsImageRenderer" "$IOS_GOLDEN_CAPTURE"
require_pattern "waitForMainRunLoopCondition" "$IOS_GOLDEN_CAPTURE"
if grep -Fq 'Date(timeIntervalSinceNow: 0.01)' "$IOS_GOLDEN_CAPTURE"; then
  echo "iOS golden capture uses a fixed 10ms run-loop wait" >&2
  exit 1
fi
python3 - "$IOS_GOLDEN_CAPTURE" <<'PY'
import pathlib
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
try:
    viewport_size_check = source.split(
        "view.visibleViewportSize = CGSize(width: width - 20, height: height - 20)", 1
    )[1].split("let scrollView = KumiNativeScrollView", 1)[0]
except IndexError as error:
    raise SystemExit("iOS golden viewport-size regression check is missing") from error

required = (
    "waitForMainRunLoopCondition(",
    "view.layoutIfNeeded()",
    "notifications.map",
    "waitForMainRunLoopTurn(",
    "notifications == [.layoutChanged]",
)
missing = [value for value in required if value not in viewport_size_check]
if missing:
    raise SystemExit(
        "iOS golden viewport-size check lacks deterministic exact-once coverage: "
        + ", ".join(missing)
    )
PY

require_file "$IOS_APP_SAMPLE"
require_pattern "KumiNativeDemoViewController" "$IOS_APP_SAMPLE"
require_pattern "KumiNativeScrollView" "$IOS_APP_SAMPLE"
require_pattern "KumiNativeRendererSample.longXhtmlFixture" "$IOS_APP_SAMPLE"
require_pattern "setXhtml" "$IOS_APP_SAMPLE"
require_pattern "--kumi-vertical-demo" "$IOS_APP_SAMPLE"
require_file "$ROOT_DIR/examples/native/fixtures/novel.xhtml"
require_pattern 'forResource: "novel"' "$IOS_APP_SAMPLE"
require_pattern "safeAreaLayoutGuide" "$IOS_APP_SAMPLE"

require_file "$IOS_APP_DELEGATE"
require_pattern "@main" "$IOS_APP_DELEGATE"
require_pattern "UIApplicationDelegate" "$IOS_APP_DELEGATE"
require_pattern "KumiNativeDemoViewController" "$IOS_APP_DELEGATE"

require_file "$IOS_INFO_PLIST"
require_pattern "CFBundleIdentifier" "$IOS_INFO_PLIST"
require_pattern "Kumi Native Demo" "$IOS_INFO_PLIST"

require_file "$IOS_XCCONFIG"
require_pattern "SWIFT_INCLUDE_PATHS" "$IOS_XCCONFIG"
require_pattern "LIBRARY_SEARCH_PATHS" "$IOS_XCCONFIG"
require_pattern "OTHER_LDFLAGS" "$IOS_XCCONFIG"
require_pattern "kumi_ffi" "$IOS_XCCONFIG"

require_file "$IOS_USAGE_SMOKE"
require_pattern "runVisibleXhtmlFixtureSmoke" "$IOS_USAGE_SMOKE"
require_pattern "runScrollingXhtmlFixtureSmoke" "$IOS_USAGE_SMOKE"
require_pattern "hasExpectedFixturePayloads" "$IOS_USAGE_SMOKE"
require_pattern "hasScrollableContent" "$IOS_USAGE_SMOKE"
require_pattern "hasFullScrollRange" "$IOS_USAGE_SMOKE"
require_pattern "hasMultiFrameVisiblePayloads" "$IOS_USAGE_SMOKE"
require_pattern "hasMultiFrameVisibleChunks" "$IOS_USAGE_SMOKE"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$IOS_USAGE_SMOKE"
require_pattern "hasStableVisibleBuffer" "$IOS_USAGE_SMOKE"
require_pattern "hasScrolledVisibleChunkRange" "$IOS_USAGE_SMOKE"
require_pattern "hasScrolledDrawEventRange" "$IOS_USAGE_SMOKE"
require_pattern "hasVisibleChunkPayloadSlices" "$IOS_USAGE_SMOKE"
require_pattern "hasVisiblePayloadSourceMapping" "$IOS_USAGE_SMOKE"
require_pattern "hasMultiFrameFixturePayloads" "$IOS_USAGE_SMOKE"

require_file "$IOS_USAGE_SMOKE_TESTS"
require_pattern "XCTestCase" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "testVisibleXhtmlFixtureSmoke" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "testScrollingXhtmlFixtureSmoke" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureTexts" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureGeometry" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureStyles" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureSourceMapping" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasHostShaperCallbacks" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasScrollableContent" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasFullScrollRange" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameVisiblePayloads" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameVisibleChunks" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasStableVisibleBuffer" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasScrolledVisibleChunkRange" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasScrolledDrawEventRange" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasVisibleChunkPayloadSlices" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasVisiblePayloadSourceMapping" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameFixturePayloads" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "imageCount" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "imageFrameCount" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "testVisibleAccessibilityItemsPreserveLabelsRolesAndSource" "$IOS_USAGE_SMOKE_TESTS"
require_pattern "testVisibleAccessibilityItemsPreserveVerticalGeometry" "$IOS_USAGE_SMOKE_TESTS"

require_pattern "layoutSource" "$ANDROID_RENDERER"
require_pattern "layoutXhtml" "$ANDROID_RENDERER"
require_pattern "validateAbiVersion" "$ANDROID_RENDERER"
require_pattern "abiVersion()" "$ANDROID_RENDERER"
require_pattern "EXPECTED_ABI_VERSION" "$ANDROID_RENDERER"
require_pattern "EXPECTED_ABI_VERSION = $header_abi_version" "$ANDROID_RENDERER"
require_pattern "EXPECTED_ABI_VERSION = $header_abi_version" "$ANDROID_PROFILE_RENDERER"
require_pattern "PROFILE_ABI_VERSION = ${header_abi_version}L" "$ANDROID_PROFILE_VALIDATOR"
require_pattern "RecordingDrawSink" "$ANDROID_RENDERER"
require_pattern "FixtureSmokeResult" "$ANDROID_RENDERER"
require_pattern "ScrollSmokeResult" "$ANDROID_RENDERER"
require_pattern "contentHeight" "$ANDROID_RENDERER"
require_pattern "hasScrollableContent" "$ANDROID_RENDERER"
require_pattern "lastViewportY" "$ANDROID_RENDERER"
require_pattern "hasFullScrollRange" "$ANDROID_RENDERER"
require_pattern "visibleFrameCount" "$ANDROID_RENDERER"
require_pattern "visibleChunkFrameCount" "$ANDROID_RENDERER"
require_pattern "visibleChunkCount" "$ANDROID_RENDERER"
require_pattern "layoutPassCount" "$ANDROID_RENDERER"
require_pattern "drawVisibleCallCount" "$ANDROID_RENDERER"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$ANDROID_RENDERER"
require_pattern "hasMultiFrameVisibleChunks" "$ANDROID_RENDERER"
require_pattern "visibleBufferResizeCount" "$ANDROID_RENDERER"
require_pattern "hasStableVisibleBuffer" "$ANDROID_RENDERER"
require_pattern "visibleChunkIndexSpan" "$ANDROID_RENDERER"
require_pattern "hasScrolledVisibleChunkRange" "$ANDROID_RENDERER"
require_pattern "drawEventYSpan" "$ANDROID_RENDERER"
require_pattern "hasScrolledDrawEventRange" "$ANDROID_RENDERER"
require_pattern "visiblePayloadSliceCount" "$ANDROID_RENDERER"
require_pattern "visiblePayloadSliceFrameCount" "$ANDROID_RENDERER"
require_pattern "hasVisibleChunkPayloadSlices" "$ANDROID_RENDERER"
require_pattern "visiblePayloadSourceMismatchCount" "$ANDROID_RENDERER"
require_pattern "hasVisiblePayloadSourceMapping" "$ANDROID_RENDERER"
require_pattern "textRunFrameCount" "$ANDROID_RENDERER"
require_pattern "rubyFrameCount" "$ANDROID_RENDERER"
require_pattern "inlineAtomFrameCount" "$ANDROID_RENDERER"
require_pattern "hasMultiFrameVisiblePayloads" "$ANDROID_RENDERER"
require_pattern "hasMultiFrameFixturePayloads" "$ANDROID_RENDERER"
require_pattern "layoutFreed" "$ANDROID_RENDERER"
require_pattern "hasExpectedFixtureTexts" "$ANDROID_RENDERER"
require_pattern "hasExpectedFixtureGeometry" "$ANDROID_RENDERER"
require_pattern "hasExpectedFixtureStyles" "$ANDROID_RENDERER"
require_pattern "hasExpectedFixtureSourceMapping" "$ANDROID_RENDERER"
require_pattern "hostShapeRunCount" "$ANDROID_RENDERER"
require_pattern "hasHostShaperCallbacks" "$ANDROID_RENDERER"
require_pattern "CountingHostShaper" "$ANDROID_RENDERER"
require_pattern "sectionId" "$ANDROID_RENDERER"
require_pattern "chunkId" "$ANDROID_RENDERER"
require_pattern "record.section_id" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "record.chunk_id" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "hasPositiveTextRunGeometry" "$ANDROID_RENDERER"
require_pattern "hasPositiveRubyGeometry" "$ANDROID_RENDERER"
require_pattern "hasPositiveInlineAtomGeometry" "$ANDROID_RENDERER"
require_pattern "hasPositiveImageGeometry" "$ANDROID_RENDERER"
require_pattern "DrawEvent.Image" "$ANDROID_RENDERER"
require_pattern "sampleXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "longXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "recordVisibleXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "smokeScrollingXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "hasExpectedFixturePayloads" "$ANDROID_RENDERER"
require_pattern "layoutFreed" "$ANDROID_USAGE_SMOKE"
require_pattern "hasExpectedFixtureTexts" "$ANDROID_USAGE_SMOKE"
require_pattern "hasExpectedFixtureGeometry" "$ANDROID_USAGE_SMOKE"
require_pattern "hasExpectedFixtureStyles" "$ANDROID_USAGE_SMOKE"
require_pattern "hasExpectedFixtureSourceMapping" "$ANDROID_USAGE_SMOKE"
require_pattern "hasHostShaperCallbacks" "$ANDROID_USAGE_SMOKE"
require_pattern "KUMI_SOURCE_FORMAT_XHTML" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "kumi_ffi_abi_version" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_abiVersion" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "DrawSinkMethods" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "visible_buffer_resize_count" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "last_visible_chunk_start_index" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "last_visible_chunk_end_index" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "last_visible_payload_slice_count" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "ensure_sink_methods" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "draw_image" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "payload.image_len" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "NewGlobalRef" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "DeleteGlobalRef" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "return static_cast<jint>(visible_len)" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "KUMI_FFI_LIB_DIR" "$ROOT_DIR/examples/native/android/CMakeLists.txt"
require_pattern "IMPORTED_LOCATION" "$ROOT_DIR/examples/native/android/CMakeLists.txt"
require_pattern "\${KUMI_FFI_LIB_DIR}/\${ANDROID_ABI}/libkumi_ffi.so" "$ROOT_DIR/examples/native/android/CMakeLists.txt"
require_pattern "getLocalVisibleRect" "$ANDROID_VIEW"
require_pattern "canvas.clipRect" "$ANDROID_VIEW"
require_pattern "setBackgroundColor(Color.WHITE)" "$ANDROID_VIEW"
require_pattern "AndroidPaintHostShaper(displayDensity)" "$ANDROID_VIEW"
require_pattern "canvas.scale(displayDensity, displayDensity)" "$ANDROID_VIEW"
require_pattern "canvas.drawText(text, x, bodyBaseline(y, height), textPaint)" "$ANDROID_VIEW"
require_pattern "canvas.drawText(text, rubyX + rubyWidth * 0.5f, rubyBaseline, textPaint)" "$ANDROID_VIEW"
require_pattern "imageProvider" "$ANDROID_VIEW"
require_pattern "canvas.drawBitmap" "$ANDROID_VIEW"
require_pattern "verticalLayoutCache" "$ANDROID_VIEW"
require_pattern "MAX_VERTICAL_LAYOUT_CACHE_ENTRIES" "$ANDROID_VIEW"
require_pattern "verticalLayoutBuildCount" "$ANDROID_VIEW"
require_pattern "fontFeatureSettings = \"'vert' 1\"" "$ANDROID_VIEW"
require_pattern "private val verticalTextPaint" "$ANDROID_VIEW"
require_pattern "KumiVerticalTextLayout.create(text, height, textPaint, verticalTextPaint)" "$ANDROID_VIEW"
require_pattern "horizontal.measureText(glyph)" "$ANDROID_VERTICAL_LAYOUT"
require_pattern "vertical.getTextBounds" "$ANDROID_VERTICAL_LAYOUT"
require_pattern "canvas.rotate(90f" "$ANDROID_VIEW"
require_pattern "INLINE_ATOM_TATE_CHU_YOKO" "$ANDROID_VIEW"
require_pattern "setXhtml" "$ANDROID_VIEW"
require_pattern "relayoutForViewport" "$ANDROID_VIEW"
require_pattern "clearLayoutAndAccessibilityCache" "$ANDROID_VIEW"
python3 - "$ANDROID_VIEW" <<'PY'
import pathlib
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
start = "    private fun drawVerticalText("
end = "    private fun drawCenteredHorizontalText("
if start not in source or end not in source:
    raise SystemExit("missing Android vertical draw static-check boundary")
body = source.split(start, 1)[1].split(end, 1)[0]
if "fontFeatureSettings" in body:
    raise SystemExit("vertical draw changes font features inside the run path")
if "Paint(" in body:
    raise SystemExit("vertical draw allocates Paint inside the run path")
PY
require_file "$ANDROID_VERTICAL_LAYOUT"
require_pattern "private external fun segments" "$ANDROID_VERTICAL_LAYOUT"
require_pattern "private external fun positions" "$ANDROID_VERTICAL_LAYOUT"
require_pattern "KumiVerticalGlyphCell" "$ANDROID_VERTICAL_LAYOUT"
require_pattern "verticalXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "recordVisibleVerticalXhtmlFixture" "$ANDROID_RENDERER"
require_pattern "data class AccessibilityItem" "$ANDROID_RENDERER"
require_pattern "interface AccessibilitySink" "$ANDROID_RENDERER"
require_pattern "fun recordAccessibilityAction" "$ANDROID_RENDERER"
require_pattern "external fun accessibilityVisible" "$ANDROID_RENDERER"
require_pattern "val recordIndex: Int" "$ANDROID_RENDERER"
require_pattern "accessibilityVisibleCallCount" "$ANDROID_RENDERER"
require_file "$ANDROID_GOLDEN_TESTS"
require_pattern "KumiNativeGoldenDiff" "$ANDROID_GOLDEN_TESTS"
require_pattern "CAPTURE_WIDTH = 390" "$ANDROID_GOLDEN_TESTS"
require_pattern "nativeAccessibilityItems" "$ANDROID_GOLDEN_TESTS"
require_pattern "imageCount" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "imageFrameCount" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "visibleAccessibilityRecordsPreserveLabelsRolesAndSourceRanges" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "nativeViewExposesRoleSpecificVirtualNodesAndFocus" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "verticalViewExposesTateChuYokoGeometry" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "scrollingRefreshesVisibleAccessibilitySourceRanges" "$ANDROID_USAGE_SMOKE_TESTS"

require_pattern "AccessibilitySinkMethods" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "record_accessibility_action" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_accessibilityVisible" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "payload.accessibility_offset" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "payload.accessibility_len" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "record.source_start" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "record.source_end" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "getAccessibilityNodeProvider" "$ANDROID_VIEW"
require_pattern "AccessibilityNodeProvider" "$ANDROID_VIEW"
require_pattern "AccessibilityEventSink" "$ANDROID_VIEW"
require_pattern "accessibilityItemsDirty" "$ANDROID_VIEW"
require_pattern "ensureAccessibilityItemsCurrent" "$ANDROID_VIEW"
require_pattern "nativeAccessibilityItems" "$ANDROID_VIEW"
require_pattern "dispatchHoverEvent" "$ANDROID_VIEW"
require_pattern "override fun findFocus" "$ANDROID_VIEW"
require_pattern "ACTION_ACCESSIBILITY_FOCUS" "$ANDROID_VIEW"
for forbidden in "accessibilityVisible(" "ensureAccessibilityItemsCurrent(" "nativeAccessibilityItems" "accessibilityExtractor.extract"; do
  require_pattern_absent_between "$forbidden" "fun relayoutForViewport" "private fun installLayout" "$ANDROID_VIEW"
  require_pattern_absent_between "$forbidden" "override fun onDraw" "override fun computeVerticalScrollRange" "$ANDROID_VIEW"
  require_pattern_absent_between "$forbidden" "internal fun onViewportChanged" "private fun prepareForLayoutReplacement" "$ANDROID_VIEW"
  require_pattern_absent_between "$forbidden" "override fun onScrollChanged" "override fun sendAccessibilityEventUnchecked" "$ANDROID_SCROLL_VIEW"
done
for forbidden in "actionQuery(" "renderer.actionAt(" "accessibilityExtractor.extract" "decode_utf8("; do
  require_pattern_absent_between "$forbidden" "override fun onDraw" "override fun computeVerticalScrollRange" "$ANDROID_VIEW"
  require_pattern_absent_between "$forbidden" "internal fun onViewportChanged" "private fun prepareForLayoutReplacement" "$ANDROID_VIEW"
  require_pattern_absent_between "$forbidden" "override fun onScrollChanged" "override fun sendAccessibilityEventUnchecked" "$ANDROID_SCROLL_VIEW"
done
for forbidden in "getAccessibilityNodeProvider(" "createAccessibilityNodeInfo("; do
  require_pattern_absent_between "$forbidden" "override fun onScrollChanged" "override fun sendAccessibilityEventUnchecked" "$ANDROID_SCROLL_VIEW"
done
require_pattern "override fun sendAccessibilityEventUnchecked" "$ANDROID_SCROLL_VIEW"
require_pattern "sendAccessibilityEventUncheckedToFramework" "$ANDROID_SCROLL_VIEW"
require_pattern_absent_between "TYPE_VIEW_SCROLLED" "override fun onScrollChanged" "override fun sendAccessibilityEventUnchecked" "$ANDROID_SCROLL_VIEW"

require_file "$ANDROID_ACTIVITY"
require_pattern "KumiNativeDemoActivity" "$ANDROID_ACTIVITY"
require_pattern "KumiNativeScrollView" "$ANDROID_ACTIVITY"
require_pattern "KumiNativeRendererSample.longXhtmlFixture" "$ANDROID_ACTIVITY"
require_pattern "setContentView" "$ANDROID_ACTIVITY"
require_pattern "setXhtml" "$ANDROID_ACTIVITY"
require_pattern "VERTICAL_DEMO_EXTRA" "$ANDROID_ACTIVITY"
require_pattern "novel.xhtml" "$ANDROID_ACTIVITY"
require_pattern "WindowInsets.Type.systemBars()" "$ANDROID_ACTIVITY"
require_pattern "GOLDEN_CAPTURE_EXTRA" "$ANDROID_ACTIVITY"

require_file "$ROOT_DIR/scripts/check-ios-native-goldens.sh"
require_file "$ROOT_DIR/scripts/check-android-native-goldens.sh"
for golden_dir in "$ROOT_DIR"/examples/native/goldens/ios-*; do
  require_file "$golden_dir/${golden_dir##*/}-horizontal.png"
  require_file "$golden_dir/${golden_dir##*/}-vertical.png"
done
require_file "$ROOT_DIR/examples/native/goldens/android-api36/android-api36-horizontal.png"
require_file "$ROOT_DIR/examples/native/goldens/android-api36/android-api36-vertical.png"

require_file "$ANDROID_MANIFEST"
require_pattern "KumiNativeDemoActivity" "$ANDROID_MANIFEST"
require_pattern "android.intent.action.MAIN" "$ANDROID_MANIFEST"
require_pattern "android.intent.category.LAUNCHER" "$ANDROID_MANIFEST"

require_file "$ANDROID_SETTINGS_GRADLE"
require_pattern "include(\":app\")" "$ANDROID_SETTINGS_GRADLE"

require_file "$ANDROID_GRADLE_PROPERTIES"
require_pattern "android.useAndroidX=true" "$ANDROID_GRADLE_PROPERTIES"

require_file "$ANDROID_ROOT_GRADLE"
require_pattern "com.android.application" "$ANDROID_ROOT_GRADLE"
require_pattern "org.jetbrains.kotlin.android" "$ANDROID_ROOT_GRADLE"

require_file "$ANDROID_APP_GRADLE"
require_pattern "externalNativeBuild" "$ANDROID_APP_GRADLE"
require_pattern "org.jetbrains.kotlin.android" "$ANDROID_APP_GRADLE"
require_pattern "kumiFfiLibDir" "$ANDROID_APP_GRADLE"
require_pattern "CMakeLists.txt" "$ANDROID_APP_GRADLE"
require_pattern "pickFirsts" "$ANDROID_APP_GRADLE"
require_pattern "androidx.test.ext:junit" "$ANDROID_APP_GRADLE"
require_pattern "androidx.test:runner" "$ANDROID_APP_GRADLE"
require_pattern 'flavorDimensions += "profile"' "$ANDROID_APP_GRADLE"
require_pattern 'create("standard")' "$ANDROID_APP_GRADLE"
require_pattern 'create("profile")' "$ANDROID_APP_GRADLE"
require_pattern 'buildConfig = true' "$ANDROID_APP_GRADLE"
require_pattern '"kumiGitRevision"' "$ANDROID_APP_GRADLE"
require_pattern '"kumiGitTreeState"' "$ANDROID_APP_GRADLE"
require_pattern '"kumiFixtureSha256"' "$ANDROID_APP_GRADLE"
require_pattern '"kumiProfileHarnessVersion"' "$ANDROID_APP_GRADLE"
require_pattern '"../../profile/schema"' "$ANDROID_APP_GRADLE"

for profile_file in \
  "$ANDROID_STANDARD_PROFILE_PROBE" \
  "$ANDROID_PROFILE_PROBE" \
  "$ANDROID_PROFILE_CONTRACT" \
  "$ANDROID_PROFILE_RECORDER" \
  "$ANDROID_PROFILE_ATOMIC_WRITER" \
  "$ANDROID_PROFILE_TEST" \
  "$ANDROID_PROFILE_CHECK"; do
  require_file "$profile_file"
done
require_pattern '@file:JvmName("KumiNativeProfileProbe")' "$ANDROID_STANDARD_PROFILE_PROBE"
require_pattern 'System.nanoTime()' "$ANDROID_PROFILE_PROBE"
require_pattern 'KumiNativeProfileRecorder.current' "$ANDROID_PROFILE_PROBE"
if grep -E 'System\.nanoTime|KumiNativeProfileRecorder|KumiNativeProfileController' "$ANDROID_STANDARD_PROFILE_PROBE" >/dev/null; then
  echo "standard Android profile probe contains profile-only work" >&2
  exit 1
fi
if ! diff -u \
  <(sed -n 's/^public inline fun/public inline fun/p' "$ANDROID_STANDARD_PROFILE_PROBE" | sed 's/ = operation()$//' | sed 's/ = Unit$//') \
  <(sed -n 's/^public inline fun/public inline fun/p' "$ANDROID_PROFILE_PROBE" | sed 's/ {$//' | sed 's/ = operation()$//') \
  >/dev/null; then
  echo "standard/profile Android probe signatures differ" >&2
  exit 1
fi
require_pattern 'KumiNativeProfileStatistics' "$ANDROID_PROFILE_CONTRACT"
require_pattern 'KumiNativeProfileBufferCapacities' "$ANDROID_PROFILE_RECORDER"
require_pattern 'KumiNativeProfileOutput' "$ANDROID_PROFILE_RECORDER"
require_pattern 'KumiNativeProfileAtomicWriter.writeAtomically' "$ANDROID_PROFILE_RECORDER"
require_pattern 'object KumiNativeProfileAtomicWriter' "$ANDROID_PROFILE_ATOMIC_WRITER"
require_pattern 'passing-scroll.json' "$ANDROID_PROFILE_TEST"
require_pattern 'failed-layout.json' "$ANDROID_PROFILE_TEST"

require_file "$ANDROID_USAGE_SMOKE"
require_pattern "runVisibleXhtmlFixtureSmoke" "$ANDROID_USAGE_SMOKE"
require_pattern "runScrollingXhtmlFixtureSmoke" "$ANDROID_USAGE_SMOKE"
require_pattern "hasExpectedFixturePayloads" "$ANDROID_USAGE_SMOKE"
require_pattern "hasScrollableContent" "$ANDROID_USAGE_SMOKE"
require_pattern "hasFullScrollRange" "$ANDROID_USAGE_SMOKE"
require_pattern "hasMultiFrameVisiblePayloads" "$ANDROID_USAGE_SMOKE"
require_pattern "hasMultiFrameVisibleChunks" "$ANDROID_USAGE_SMOKE"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$ANDROID_USAGE_SMOKE"
require_pattern "hasStableVisibleBuffer" "$ANDROID_USAGE_SMOKE"
require_pattern "hasScrolledVisibleChunkRange" "$ANDROID_USAGE_SMOKE"
require_pattern "hasScrolledDrawEventRange" "$ANDROID_USAGE_SMOKE"
require_pattern "hasVisibleChunkPayloadSlices" "$ANDROID_USAGE_SMOKE"
require_pattern "hasVisiblePayloadSourceMapping" "$ANDROID_USAGE_SMOKE"
require_pattern "hasMultiFrameFixturePayloads" "$ANDROID_USAGE_SMOKE"
require_pattern "external fun drawVisible" "$ANDROID_RENDERER"
require_pattern "): Int" "$ANDROID_RENDERER"
require_pattern "external fun visibleBufferResizeCount" "$ANDROID_RENDERER"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_visibleBufferResizeCount" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "external fun lastVisibleChunkStartIndex" "$ANDROID_RENDERER"
require_pattern "external fun lastVisibleChunkEndIndex" "$ANDROID_RENDERER"
require_pattern "external fun lastVisiblePayloadSliceCount" "$ANDROID_RENDERER"
require_pattern "external fun lastVisiblePayloadSourceMismatchCount" "$ANDROID_RENDERER"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_lastVisibleChunkStartIndex" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_lastVisibleChunkEndIndex" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_lastVisiblePayloadSliceCount" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"
require_pattern "Java_dev_kumi_sample_KumiNativeRendererSample_lastVisiblePayloadSourceMismatchCount" "$ROOT_DIR/examples/native/android/app/src/main/cpp/kumi_native_bridge_sample.cpp"

require_file "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "AndroidJUnit4" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "visibleXhtmlFixtureSmoke" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "scrollingXhtmlFixtureSmoke" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureTexts" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureGeometry" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureStyles" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasExpectedFixtureSourceMapping" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasHostShaperCallbacks" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasScrollableContent" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasFullScrollRange" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameVisiblePayloads" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameVisibleChunks" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasRetainedLayoutAcrossScrollFrames" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasStableVisibleBuffer" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasScrolledVisibleChunkRange" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasScrolledDrawEventRange" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasVisibleChunkPayloadSlices" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasVisiblePayloadSourceMapping" "$ANDROID_USAGE_SMOKE_TESTS"
require_pattern "hasMultiFrameFixturePayloads" "$ANDROID_USAGE_SMOKE_TESTS"

require_file "$ANDROID_SCROLL_VIEW"
require_pattern "class KumiNativeScrollView" "$ANDROID_SCROLL_VIEW"
require_pattern "KumiNativeTextView" "$ANDROID_SCROLL_VIEW"
