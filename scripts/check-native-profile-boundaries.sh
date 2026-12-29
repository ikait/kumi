#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 "${ROOT_DIR}/scripts/check-native-profile-source-contract.py" --root "${ROOT_DIR}"
ANDROID_DIR="${ROOT_DIR}/examples/native/android"
STANDARD_PROBE="${ANDROID_DIR}/app/src/standard/java/dev/pine/sample/PineNativeProfileProbe.kt"
PROFILE_PROBE="${ANDROID_DIR}/app/src/profile/java/dev/pine/sample/PineNativeProfileProbe.kt"
STANDARD_RENDERER="${ANDROID_DIR}/app/src/standard/java/dev/pine/sample/PineNativeRendererSample.kt"
PROFILE_RENDERER="${ANDROID_DIR}/app/src/profile/java/dev/pine/sample/PineNativeRendererSample.kt"
STANDARD_VIEW="${ANDROID_DIR}/app/src/standard/java/dev/pine/sample/PineNativeTextView.kt"
PROFILE_VIEW="${ANDROID_DIR}/app/src/profile/java/dev/pine/sample/PineNativeTextView.kt"
MODEL_CHECK="${ROOT_DIR}/scripts/AndroidDefaultVariantModelCheck.java"
MODEL_READER="${ROOT_DIR}/scripts/read-android-build-model.sh"
PROFILE_TEST="${ANDROID_DIR}/app/src/androidTestProfile/java/dev/pine/sample/PineNativeProfileTest.kt"
BOUNDARY_SCRIPT="${ROOT_DIR}/scripts/check-native-profile-boundaries.sh"
GRADLE_BIN="${GRADLE_BIN:-}"

if [[ -z "${GRADLE_BIN}" ]]; then
  GRADLE_BIN="$(find "${HOME}/.gradle/wrapper/dists" -path '*/bin/gradle' -type f 2>/dev/null | sort -V | tail -1)"
fi
[[ -x "${GRADLE_BIN}" ]] || {
  echo "Gradle executable not found; set GRADLE_BIN" >&2
  exit 1
}
for required_file in \
  "${STANDARD_PROBE}" \
  "${PROFILE_PROBE}" \
  "${STANDARD_RENDERER}" \
  "${PROFILE_RENDERER}" \
  "${STANDARD_VIEW}" \
  "${PROFILE_VIEW}" \
  "${PROFILE_TEST}" \
  "${MODEL_CHECK}" \
  "${MODEL_READER}"; do
  [[ -f "${required_file}" ]] || {
    echo "missing Android boundary input: ${required_file}" >&2
    exit 1
  }
done

python3 - "${PROFILE_TEST}" <<'PY'
import pathlib
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
assert 'appVersion = "1.0"' not in source, "profile output hardcodes appVersion"
assert 'buildConfiguration = "profileDebug"' not in source, (
    "profile output hardcodes buildConfiguration"
)
for generated_field in (
    "BuildConfig.VERSION_NAME",
    "BuildConfig.FLAVOR",
    "BuildConfig.BUILD_TYPE",
):
    assert generated_field in source, f"profile output does not use {generated_field}"
PY

python3 - "${BOUNDARY_SCRIPT}" <<'PY'
import pathlib
import re
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
normalized_source = re.sub(r"\s+", " ", source)
for required_target in (
    '"dev.pine.sample.PineNativeTextView", "drawVerticalText"',
    '"dev.pine.sample.PineVerticalTextLayout", "create"',
):
    assert required_target in normalized_source, (
        f"missing vertical bytecode target: {required_target}"
    )
assert "cp " + '"${STANDARD_RENDERER}"' not in source, (
    "standard bytecode baseline copies current renderer source"
)
assert "xargs" + " dirname" not in source, (
    "NDK lookup passes a possibly spaced path through xargs"
)
assert "dirname " + '"${LLVM_NM_PATH}"' in source, (
    "NDK lookup does not quote llvm-nm path"
)
PY

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

python3 - "${STANDARD_PROBE}" "${PROFILE_PROBE}" <<'PY'
import pathlib
import re
import sys

standard = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
profile = pathlib.Path(sys.argv[2]).read_text(encoding="utf-8")
signature = re.compile(r"public inline fun(?: <[^>]+>)? ([^(]+\([^)]*\))")
standard_signatures = signature.findall(standard)
profile_signatures = signature.findall(profile)
assert standard_signatures, "standard probe has no public inline functions"
assert standard_signatures == profile_signatures, (
    "standard/profile probe signatures differ",
    standard_signatures,
    profile_signatures,
)
assert "System.nanoTime" not in standard
assert "Recorder" not in standard
assert "operation()" in standard
assert "System.nanoTime" in profile
assert "Recorder" in profile
PY

python3 - \
  "${STANDARD_RENDERER}" \
  "${PROFILE_RENDERER}" \
  "${STANDARD_VIEW}" \
  "${PROFILE_VIEW}" <<'PY'
import pathlib
import sys


def replace_count(source, old, new, expected=1):
    actual = source.count(old)
    assert actual == expected, ("unexpected profile wrapper count", old, actual, expected)
    return source.replace(old, new)


def unwrap_nested(source, opening, first_prefix=None):
    lines = source.splitlines(keepends=True)
    opening_text = opening.strip()
    indices = [index for index, line in enumerate(lines) if line.strip() == opening_text]
    assert len(indices) == 1, ("nested profile wrapper was not found uniquely", opening, indices)
    start = indices[0]
    actual_opening = lines[start].rstrip("\n")
    indent = actual_opening[: len(actual_opening) - len(actual_opening.lstrip())]
    closing = [
        index
        for index in range(start + 1, len(lines))
        if lines[index].rstrip("\n") == indent + "}"
    ]
    assert closing, ("nested profile wrapper has no closing brace", opening)
    end = closing[0]
    body = []
    for line in lines[start + 1 : end]:
        if line.strip():
            assert line.startswith(indent + "    "), ("profile wrapper body is not indented", opening, line)
            body.append(line[4:])
        else:
            body.append(line)
    if first_prefix is not None:
        assert body and body[0].startswith(indent)
        body[0] = indent + first_prefix + body[0][len(indent) :]
    lines[start : end + 1] = body
    return "".join(lines)


def normalize_renderer(source):
    source = replace_count(
        source,
        "): FloatArray = pineProfileHostShapeRun {",
        "): FloatArray {",
    )
    source = replace_count(source, "            advances\n", "            return advances\n")
    draw_start = source.index("    fun drawVisible(\n")
    draw_end = source.index("\n\n    var accessibilityVisibleCallCount", draw_start)
    source = source[:draw_start] + """    external fun drawVisible(
        layoutHandle: Long,
        viewportX: Float,
        viewportY: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        sink: DrawSink,
    ): Int""" + source[draw_end:]
    return source


def normalize_view(source):
    source = replace_count(
        source,
        "            pineProfilePrepareLayout(candidateLayoutHandle)\n",
        "",
    )
    for opening, first_prefix in (
        ("            candidateLayoutHandle = pineProfileCoreRelayout {", "candidateLayoutHandle = "),
        ("        pineProfileViewDraw {", None),
        ("        pineProfileViewportUpdate {", None),
        ("                pineProfileAccessibilityExtraction {", None),
        ("                pineProfileAccessibilityCacheUpdate {", None),
    ):
        source = unwrap_nested(source, opening, first_prefix)
    for old, new, count in (
        ("        get() = pineProfileAccessibilityAccessor {", "        get() {", 1),
        ("    ) = pineProfileDrawTextRun {", "    ) {", 1),
        ("    ) = pineProfileDrawImage {", "    ) {", 1),
        ("return@pineProfileDrawTextRun", "return", 1),
        ("return@pineProfileDrawImage", "return", 1),
        ("return@pineProfileViewDraw", "return", 2),
    ):
        source = replace_count(source, old, new, count)
    return replace_count(
        source,
        "            accessibilityItems\n",
        "            return accessibilityItems\n",
    )


def assert_source_parity(standard, profile, normalizer, name):
    normalized = normalizer(profile)
    assert "pineProfile" not in normalized, f"unrecognized profile wrapper remains in {name}"
    assert standard == normalized, f"non-wrapper source difference in {name}"


standard_renderer = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
profile_renderer = pathlib.Path(sys.argv[2]).read_text(encoding="utf-8")
standard_view = pathlib.Path(sys.argv[3]).read_text(encoding="utf-8")
profile_view = pathlib.Path(sys.argv[4]).read_text(encoding="utf-8")
assert_source_parity(standard_renderer, profile_renderer, normalize_renderer, "renderer")
assert_source_parity(standard_view, profile_view, normalize_view, "view")

try:
    assert_source_parity(
        standard_renderer,
        profile_renderer + "\ninternal const val oneSidedMutation = 1\n",
        normalize_renderer,
        "renderer mutation",
    )
except AssertionError:
    pass
else:
    raise AssertionError("source parity guard accepted a one-sided non-wrapper mutation")
PY

"${GRADLE_BIN}" \
  -p "${ANDROID_DIR}" \
  :app:assembleStandardDebug \
  :app:assembleProfileDebug \
  :app:lintStandardDebug \
  :app:lintProfileDebug \
  --rerun-tasks \
  "-PpineFfiLibDir=${ROOT_DIR}/dist/android/jniLibs" >/dev/null

CLASS_DIR="${ANDROID_DIR}/app/build/tmp/kotlin-classes/standardDebug"
PROFILE_CLASS_DIR="${ANDROID_DIR}/app/build/tmp/kotlin-classes/profileDebug"
[[ -d "${CLASS_DIR}" && -d "${PROFILE_CLASS_DIR}" ]] || {
  echo "missing Android Kotlin classes" >&2
  exit 1
}
if find "${CLASS_DIR}" -type f \
  -name 'PineNativeProfile*.class' \
  ! -name 'PineNativeProfileProbe.class' \
  ! -name 'PineNativeProfileLaunch.class' \
  | grep . >/dev/null; then
  echo "standard Kotlin output contains profile-only contract classes" >&2
  exit 1
fi

CURRENT_JAVAP="${WORK_DIR}/current.javap"
for variant in standardDebug profileDebug; do
  variant_class_dir="${ANDROID_DIR}/app/build/tmp/kotlin-classes/${variant}"
  find "${variant_class_dir}/dev/pine/sample" -type f -name '*.class' \
    | sed 's#^.*/dev/pine/sample/#dev.pine.sample.#; s/\.class$//' \
    | sort >"${WORK_DIR}/${variant}.all-classes"
  if [[ "${variant}" == "profileDebug" ]]; then
    grep -Ev '^dev\.pine\.sample\.PineNativeProfile' \
      "${WORK_DIR}/${variant}.all-classes" >"${WORK_DIR}/${variant}.common-classes"
    grep -E '^dev\.pine\.sample\.PineNativeProfile(Probe|Launch)$' \
      "${WORK_DIR}/${variant}.all-classes" >>"${WORK_DIR}/${variant}.common-classes"
    sort -o "${WORK_DIR}/${variant}.common-classes" \
      "${WORK_DIR}/${variant}.common-classes"
  else
    cp "${WORK_DIR}/${variant}.all-classes" "${WORK_DIR}/${variant}.common-classes"
  fi
  find "${variant_class_dir}/dev/pine/sample" -type f -name '*.class' \
    | sed 's#^.*/dev/pine/sample/#dev.pine.sample.#; s/\.class$//' \
    | grep -E '^dev\.pine\.sample\.(PineNative(RendererSample|TextView)|PositiveVirtualIdAllocator)' \
    | sort >"${WORK_DIR}/${variant}.classes"
  while IFS= read -r owner; do
    printf 'OWNER %s\n' "${owner}"
    javap -classpath "${variant_class_dir}" -p -s "${owner}"
  done <"${WORK_DIR}/${variant}.common-classes" >"${WORK_DIR}/${variant}.api"
done
python3 - \
  "${WORK_DIR}/standardDebug.all-classes" \
  "${WORK_DIR}/profileDebug.all-classes" \
  "${WORK_DIR}/standardDebug.common-classes" \
  "${WORK_DIR}/profileDebug.common-classes" \
  "${WORK_DIR}/standardDebug.classes" \
  "${WORK_DIR}/profileDebug.classes" \
  "${WORK_DIR}/standardDebug.api" \
  "${WORK_DIR}/profileDebug.api" <<'PY'
import pathlib
import re
import sys


def public_api(path):
    result = {}
    owner = None
    declaration = None
    members = []
    descriptor_expected = False

    def flush():
        if owner is not None and declaration is not None and re.match(
            r"^(public|protected) ", declaration
        ):
            result[owner] = (declaration, tuple(members))

    for line in pathlib.Path(path).read_text(encoding="utf-8").splitlines():
        if line.startswith("OWNER "):
            flush()
            owner = line.removeprefix("OWNER ")
            declaration = None
            members = []
            descriptor_expected = False
            continue
        normalized = re.sub(
            r"app_(?:standardDebug|profileDebug)", "app_VARIANT", line
        )
        normalized = normalized.replace(" final native ", " final ")
        if declaration is None and re.match(
            r"^(?:public|protected|final|abstract|class|interface|enum).*[ {]$",
            normalized,
        ):
            declaration = normalized
        if re.match(r"^  (public|protected) ", normalized):
            members.append(normalized.strip())
            descriptor_expected = True
        elif descriptor_expected and normalized.strip().startswith("descriptor:"):
            members.append(normalized.strip())
            descriptor_expected = False
        elif normalized.strip():
            descriptor_expected = False
    flush()
    return result


standard_all = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").splitlines()
profile_all = pathlib.Path(sys.argv[2]).read_text(encoding="utf-8").splitlines()
standard_common = pathlib.Path(sys.argv[3]).read_text(encoding="utf-8").splitlines()
profile_common = pathlib.Path(sys.argv[4]).read_text(encoding="utf-8").splitlines()
standard_classes = pathlib.Path(sys.argv[5]).read_text(encoding="utf-8").splitlines()
profile_classes = pathlib.Path(sys.argv[6]).read_text(encoding="utf-8").splitlines()
assert standard_common == profile_common, "standard/profile common generated class sets differ"
profile_only = sorted(set(profile_all) - set(standard_all))
expected_profile_only = sorted((
    "dev.pine.sample.PineNativeProfileAccessibility",
    "dev.pine.sample.PineNativeProfileAccessibilityBuffer",
    "dev.pine.sample.PineNativeProfileAccessibilityCountProvider",
    "dev.pine.sample.PineNativeProfileAtomicWriter",
    "dev.pine.sample.PineNativeProfileAtomicWriter$Operations",
    "dev.pine.sample.PineNativeProfileBaselineEligibility",
    "dev.pine.sample.PineNativeProfileBufferCapacities",
    "dev.pine.sample.PineNativeProfileBuild",
    "dev.pine.sample.PineNativeProfileBuildMetadata",
    "dev.pine.sample.PineNativeProfileCadenceEstimate",
    "dev.pine.sample.PineNativeProfileClock",
    "dev.pine.sample.PineNativeProfileConfiguration",
    "dev.pine.sample.PineNativeProfileConfiguration$Companion",
    "dev.pine.sample.PineNativeProfileConfigurationObservation",
    "dev.pine.sample.PineNativeProfileContractKt",
    "dev.pine.sample.PineNativeProfileController",
    "dev.pine.sample.PineNativeProfileController$Companion",
    "dev.pine.sample.PineNativeProfileController$Counters",
    "dev.pine.sample.PineNativeProfileController$WhenMappings",
    "dev.pine.sample.PineNativeProfileCounters",
    "dev.pine.sample.PineNativeProfileDisplay",
    "dev.pine.sample.PineNativeProfileDoubleBuffer",
    "dev.pine.sample.PineNativeProfileEnvironment",
    "dev.pine.sample.PineNativeProfileEnvironmentObservation",
    "dev.pine.sample.PineNativeProfileError",
    "dev.pine.sample.PineNativeProfileFailureChannel",
    "dev.pine.sample.PineNativeProfileFailureListener",
    "dev.pine.sample.PineNativeProfileFailureMinimumData",
    "dev.pine.sample.PineNativeProfileFailureStage",
    "dev.pine.sample.PineNativeProfileFixture",
    "dev.pine.sample.PineNativeProfileFootprint",
    "dev.pine.sample.PineNativeProfileInvariantValues",
    "dev.pine.sample.PineNativeProfileInvariants",
    "dev.pine.sample.PineNativeProfileJSON",
    "dev.pine.sample.PineNativeProfileKind",
    "dev.pine.sample.PineNativeProfileLaunchConfiguration",
    "dev.pine.sample.PineNativeProfileLongBuffer",
    "dev.pine.sample.PineNativeProfileMetadata",
    "dev.pine.sample.PineNativeProfileMetadataProvider",
    "dev.pine.sample.PineNativeProfileMissedEstimateUnavailableReason",
    "dev.pine.sample.PineNativeProfileOutput",
    "dev.pine.sample.PineNativeProfileOutput$androidOperations$4",
    "dev.pine.sample.PineNativeProfilePlatform",
    "dev.pine.sample.PineNativeProfilePlatformName",
    "dev.pine.sample.PineNativeProfileQuarterCounter",
    "dev.pine.sample.PineNativeProfileRecorder",
    "dev.pine.sample.PineNativeProfileRecorder$Companion",
    "dev.pine.sample.PineNativeProfileRecorderState",
    "dev.pine.sample.PineNativeProfileSampleResult",
    "dev.pine.sample.PineNativeProfileReportedInvariants",
    "dev.pine.sample.PineNativeProfileRequestedFrameRateRangeHz",
    "dev.pine.sample.PineNativeProfileResult",
    "dev.pine.sample.PineNativeProfileScroll",
    "dev.pine.sample.PineNativeProfileSemanticValidator",
    "dev.pine.sample.PineNativeProfileSemanticValidator$WhenMappings",
    "dev.pine.sample.PineNativeProfileStatistics",
    "dev.pine.sample.PineNativeProfileStatus",
    "dev.pine.sample.PineNativeProfileSummaryMs",
))
assert profile_only == expected_profile_only, (
    "profile-only generated class set changed",
    profile_only,
    expected_profile_only,
)
assert standard_classes == profile_classes, (
    "standard/profile generated renderer/view class sets differ"
)
required_duplicate_classes = {
    "dev.pine.sample.PineNativeRendererSample",
    "dev.pine.sample.PineNativeRendererSample$AccessibilityItem",
    "dev.pine.sample.PineNativeRendererSample$AccessibilitySink",
    "dev.pine.sample.PineNativeRendererSample$ActionSink",
    "dev.pine.sample.PineNativeRendererSample$AndroidPaintHostShaper",
    "dev.pine.sample.PineNativeRendererSample$DrawSink",
    "dev.pine.sample.PineNativeRendererSample$HostShaper",
    "dev.pine.sample.PineNativeTextView",
    "dev.pine.sample.PineNativeTextView$AccessibilityActionRecord",
    "dev.pine.sample.PineNativeTextView$AccessibilityBuildSink",
    "dev.pine.sample.PineNativeTextView$AccessibilityCachedNode",
    "dev.pine.sample.PineNativeTextView$AccessibilityEventSink",
    "dev.pine.sample.PineNativeTextView$AccessibilityExtractor",
    "dev.pine.sample.PineNativeTextView$AccessibilityNodeKey",
    "dev.pine.sample.PineNativeTextView$AccessibilityInteractionState",
    "dev.pine.sample.PineNativeTextView$AccessibilityStateSnapshot",
    "dev.pine.sample.PineNativeTextView$InstalledLayout",
    "dev.pine.sample.PineNativeTextView$PineAccessibilityNodeProvider",
    "dev.pine.sample.PositiveVirtualIdAllocator",
}
missing_duplicate_classes = sorted(required_duplicate_classes - set(standard_classes))
assert not missing_duplicate_classes, (
    "required duplicated renderer/view classes are missing",
    missing_duplicate_classes,
)
standard_api = public_api(sys.argv[7])
profile_api = public_api(sys.argv[8])
assert standard_api == profile_api, "standard/profile public common APIs differ"
required_public_owners = {
    "dev.pine.sample.PineNativeRendererSample",
    "dev.pine.sample.PineNativeRendererSample$AccessibilityItem",
    "dev.pine.sample.PineNativeRendererSample$AccessibilitySink",
    "dev.pine.sample.PineNativeTextView",
    "dev.pine.sample.PineNativeTextView$AccessibilityStateSnapshot",
    "dev.pine.sample.PositiveVirtualIdAllocator",
}
missing_public_owners = sorted(required_public_owners - set(standard_api))
assert not missing_public_owners, (
    "required duplicated public APIs are missing",
    missing_public_owners,
)

mutated_classes = profile_classes[:-1]
assert standard_classes != mutated_classes, "class-set parity guard accepted a missing class"
mutated_api = dict(profile_api)
mutated_owner = next(iter(mutated_api))
declaration, members = mutated_api[mutated_owner]
mutated_api[mutated_owner] = (declaration, members + ("public void oneSidedMutation();",))
assert standard_api != mutated_api, "API parity guard accepted a one-sided public member"
PY

while IFS= read -r owner; do
  printf 'OWNER %s\n' "${owner}"
  javap -classpath "${CLASS_DIR}" -c -p -s "${owner}"
done <<'EOF' >"${CURRENT_JAVAP}"
dev.pine.sample.PineNativeTextView
dev.pine.sample.PineNativeTextView$PineAccessibilityNodeProvider
dev.pine.sample.PineVerticalTextLayout
dev.pine.sample.PineNativeScrollView
dev.pine.sample.PineNativeRendererSample$AndroidPaintHostShaper
EOF

python3 - "${CURRENT_JAVAP}" <<'PY'
import pathlib
import re
import sys
import hashlib

target_specs = (
    ("dev.pine.sample.PineNativeTextView", "relayout", "()V"),
    ("dev.pine.sample.PineNativeTextView", "relayoutForViewport", "(II)V"),
    ("dev.pine.sample.PineNativeTextView", "installLayout", "(II)V"),
    ("dev.pine.sample.PineNativeTextView", "onDraw", "(Landroid/graphics/Canvas;)V"),
    (
        "dev.pine.sample.PineNativeTextView",
        "drawVerticalText",
        "(Landroid/graphics/Canvas;Ljava/lang/String;Ljava/lang/String;FFFFFI)V",
    ),
    ("dev.pine.sample.PineNativeTextView", "getNativeAccessibilityItems", "()Ljava/util/List;"),
    (
        "dev.pine.sample.PineNativeTextView",
        "drawTextRun",
        "(IILjava/lang/String;Ljava/lang/String;FFFFFFIFII)V",
    ),
    ("dev.pine.sample.PineNativeTextView", "drawImage", "(IIIFFFFFF)V"),
    ("dev.pine.sample.PineNativeTextView", "onViewportChanged$app_VARIANT", "(IIII)V"),
    ("dev.pine.sample.PineNativeTextView", "ensureAccessibilityItemsCurrent", "()V"),
    (
        "dev.pine.sample.PineNativeTextView",
        "recordVisibleRect",
        "(Landroid/graphics/Rect;Z)V",
    ),
    ("dev.pine.sample.PineNativeTextView", "recordVisibleRect", "(IIIIZ)V"),
    (
        "dev.pine.sample.PineNativeTextView$PineAccessibilityNodeProvider",
        "createAccessibilityNodeInfo",
        "(I)Landroid/view/accessibility/AccessibilityNodeInfo;",
    ),
    (
        "dev.pine.sample.PineNativeTextView$PineAccessibilityNodeProvider",
        "performAction",
        "(IILandroid/os/Bundle;)Z",
    ),
    (
        "dev.pine.sample.PineNativeTextView$PineAccessibilityNodeProvider",
        "findFocus",
        "(I)Landroid/view/accessibility/AccessibilityNodeInfo;",
    ),
    ("dev.pine.sample.PineNativeScrollView", "onScrollChanged", "(IIII)V"),
    ("dev.pine.sample.PineNativeScrollView", "relayoutTextView", "()V"),
    (
        "dev.pine.sample.PineVerticalTextLayout",
        "create",
        "(Ljava/lang/String;FLandroid/graphics/Paint;Landroid/graphics/Paint;)Ldev/pine/sample/PineVerticalRunLayout;",
    ),
    (
        "dev.pine.sample.PineNativeRendererSample$AndroidPaintHostShaper",
        "shapeRun",
        "(Ljava/lang/String;Ljava/lang/String;FIFI)[F",
    ),
)


def parse_methods(path):
    methods = {}
    owner = None
    name = None
    descriptor = None
    signature = None
    instructions = []

    def flush():
        if owner is None or name is None or descriptor is None:
            return
        key = (owner, name, descriptor)
        methods.setdefault(key, []).append(tuple(
            re.sub(
                r"\s+",
                " ",
                re.sub(
                    r"#\d+",
                    "#REF",
                    re.sub(r"app_(?:standardDebug|debug)", "app_VARIANT", instruction),
                ),
            )
            for instruction in instructions
        ))

    for line in pathlib.Path(path).read_text(encoding="utf-8").splitlines():
        # 最後のメソッドとクラス初期化子の descriptor を混ぜない。
        if line.strip() == "static {};":
            flush()
            name = descriptor = signature = None
            instructions = []
            continue
        if line.startswith("OWNER "):
            flush()
            owner = line.removeprefix("OWNER ")
            name = None
            descriptor = None
            signature = None
            instructions = []
            continue
        if re.match(r"^  (?:public|protected|private).+\);$", line):
            flush()
            signature = line.strip()
            match = re.search(r"([A-Za-z_$][\w$<>]*)\(", signature)
            assert match is not None, ("method name was not parsed", owner, signature)
            name = re.sub(
                r"\$app_(?:standardDebug|debug)$", "$app_VARIANT", match.group(1)
            )
            descriptor = None
            instructions = []
            continue
        if signature is not None and line.strip().startswith("descriptor:"):
            descriptor = line.strip().removeprefix("descriptor: ")
            continue
        instruction = re.match(r"^\s+\d+:\s+(.*)$", line)
        if instruction is not None and signature is not None:
            instructions.append(instruction.group(1))
    flush()
    return methods


# 描画に関わるメソッドの正規化した命令列の SHA-256。変更時は差分と描画結果を確認してから更新する。
baseline = {
    ("dev.pine.sample.PineNativeTextView", "relayout",
     "()V"):
        "0bc726ff047a4cba7d0821d10050d5ac0a79d724ae8ee4b734f4d52d21edbd9e",
    ("dev.pine.sample.PineNativeTextView", "relayoutForViewport",
     "(II)V"):
        "7db8d7e3005874f3ceba97fe3d64bd71fe48fe5841432c63069d3d7bdfb95e66",
    ("dev.pine.sample.PineNativeTextView", "installLayout",
     "(II)V"):
        "e45ee0e47549cdf8bd268ff45da5ac1749b95388e975f16332011a3c6af6a5a8",
    ("dev.pine.sample.PineNativeTextView", "onDraw",
     "(Landroid/graphics/Canvas;)V"):
        "ec438e40477e534401a10e0f569818aa78ee5886cd549825707cc173e31c27a5",
    ("dev.pine.sample.PineNativeTextView", "drawVerticalText",
     "(Landroid/graphics/Canvas;Ljava/lang/String;Ljava/lang/String;FFFFFI)V"):
        "91341b8d66bc4031221a1d414017fba13eb769679fe8f871676b6b2e15b5ad17",
    ("dev.pine.sample.PineNativeTextView", "getNativeAccessibilityItems",
     "()Ljava/util/List;"):
        "cc3f8b09a859608df33f37d208a1a8d0b15270b9613fbdd0780c838fb779de8d",
    ("dev.pine.sample.PineNativeTextView", "drawTextRun",
     "(IILjava/lang/String;Ljava/lang/String;FFFFFFIFII)V"):
        "01fd56f1191b60d0fb6b340e5617a1ab489dba933bbc3eb8ee5d3f0ff515f6c3",
    ("dev.pine.sample.PineNativeTextView", "drawImage",
     "(IIIFFFFFF)V"):
        "f42dd5ef1fa69dce47cf836457bdd254b930f7c20d1af6d06f1734cf9ff4a6cc",
    ("dev.pine.sample.PineNativeTextView", "onViewportChanged$app_VARIANT",
     "(IIII)V"):
        "d2403a8629517d6f8b1a6a6c53ed2e48ba468f33200474aef2fbbdfcaa3e9364",
    ("dev.pine.sample.PineNativeTextView", "recordVisibleRect",
     "(Landroid/graphics/Rect;Z)V"):
        "89b3f4adb74f8ca9458a2a6bf33717588d855ad94bfa78d4ed2b92ff2b6a7d8f",
    ("dev.pine.sample.PineNativeTextView", "recordVisibleRect",
     "(IIIIZ)V"):
        "75502ad0287d989c2c9fdec4912c3f85a269f964960cec3b77a9e859f2b2e88a",
    ("dev.pine.sample.PineNativeScrollView", "onScrollChanged",
     "(IIII)V"):
        "21fb5a7b109917ee4a081c4eda158974cf1603269f6f3bbbdb624579b3f46819",
    ("dev.pine.sample.PineNativeScrollView", "relayoutTextView",
     "()V"):
        "dd982ee097215499355ea3e56b743edcc26f58a3ccc68ef16105924f0c8281a8",
    ("dev.pine.sample.PineVerticalTextLayout", "create",
     "(Ljava/lang/String;FLandroid/graphics/Paint;Landroid/graphics/Paint;)Ldev/pine/sample/PineVerticalRunLayout;"):
        "40a5e4af501ad872b99103780d119d6e05dc9e2de40f0dff1930839f025a6a25",
    ("dev.pine.sample.PineNativeRendererSample$AndroidPaintHostShaper", "shapeRun",
     "(Ljava/lang/String;Ljava/lang/String;FIFI)[F"):
        "4f2f13972583e76fe857f6b82dc5ee35e2995e778dced6008d314d384b2b5db2",
}


def digest(body):
    return hashlib.sha256("\n".join(body).encode()).hexdigest()


def select_targets(methods):
    selected = {}
    for spec in target_specs:
        bodies = methods.get(spec, [])
        assert len(bodies) == 1, ("target method must exist exactly once", spec, len(bodies))
        selected[spec] = bodies[0]
    return selected


current_methods = parse_methods(sys.argv[1])
current = select_targets(current_methods)
unlisted_specs = [spec for spec in baseline if spec not in target_specs]
assert not unlisted_specs, ("baseline has methods outside the targets", unlisted_specs)


def differing_specs(candidate):
    return sorted(
        spec for spec in baseline
        if digest(candidate[spec]) != baseline[spec]
    )


assert not differing_specs(current), (
    "standard hot-path bytecode differs from baseline",
    differing_specs(current),
)

for mutated_spec in baseline:
    mutated = dict(current)
    mutated[mutated_spec] = mutated[mutated_spec] + ("nop",)
    assert differing_specs(mutated) == [mutated_spec], (
        "bytecode comparison missed a current method mutation",
        mutated_spec,
    )

missing_mutation = dict(current_methods)
missing_mutation.pop(target_specs[0])
try:
    select_targets(missing_mutation)
except AssertionError:
    pass
else:
    raise AssertionError("bytecode target guard accepted a missing owner/name/descriptor")

duplicate_mutation = dict(current_methods)
duplicate_mutation[target_specs[0]] = duplicate_mutation[target_specs[0]] * 2
try:
    select_targets(duplicate_mutation)
except AssertionError:
    pass
else:
    raise AssertionError("bytecode target guard accepted a duplicate owner/name/descriptor")

forbidden = (
    "PineNativeProfileProbe",
    "System.nanoTime",
    "kotlin/jvm/functions/Function0",
    "PineNativeProfileRecorder",
    "PineNativeProfileController",
    "PINE_NATIVE_PROFILE",
    "$Lambda$",
)
for spec, body in current.items():
    for marker in forbidden:
        assert all(marker not in instruction for instruction in body), (
            f"standard target bytecode contains {marker}: {spec}"
        )

on_draw = current[(
    "dev.pine.sample.PineNativeTextView",
    "onDraw",
    "(Landroid/graphics/Canvas;)V",
)]
assert any("PineNativeRendererSample.drawVisible" in line for line in on_draw), (
    "PineNativeTextView.onDraw must directly call PineNativeRendererSample.drawVisible"
)
PY

RECORDER_JAVAP="${WORK_DIR}/recorder.javap"
javap -classpath "${PROFILE_CLASS_DIR}" -c -p -s \
  dev.pine.sample.PineNativeProfileRecorder >"${RECORDER_JAVAP}"
CONTROLLER_JAVAP="${WORK_DIR}/controller.javap"
javap -classpath "${PROFILE_CLASS_DIR}" -c -p -s \
  dev.pine.sample.PineNativeProfileController >"${CONTROLLER_JAVAP}"
python3 - "${RECORDER_JAVAP}" "${CONTROLLER_JAVAP}" <<'PY'
import pathlib
import re
import sys

bytecode = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
match = re.search(
    r"public final boolean recordAndroidCallback\(long, long, boolean, long, double\);"
    r"(?P<body>[\s\S]*?)(?=^  (?:public|protected|private).+\);|^}$)",
    bytecode,
    re.MULTILINE,
)
assert match is not None, "primitive Android callback recorder signature was not found"
body = match.group("body")
assert "descriptor: (JJZJD)Z" in body
for marker in ("java.lang.Long", "Long.valueOf", "Long.longValue"):
    assert marker not in body, f"Android callback recorder boxes interval through {marker}"

controller = pathlib.Path(sys.argv[2]).read_text(encoding="utf-8")
callback_match = re.search(
    r"private final void measureAccessibilityPair\(long\);"
    r"(?P<body>[\s\S]*?)(?=^  (?:public|protected|private).+\);|^})",
    controller,
    re.MULTILINE,
)
assert callback_match is not None, "accessibility measurement callback was not found"
callback = callback_match.group("body")
for marker in (
    "kotlin/jvm/functions/Function0.invoke",
    "java/lang/Integer.valueOf",
    "java/lang/Number.intValue",
):
    assert marker not in callback, f"accessibility count provider boxes through {marker}"
assert "PineNativeProfileAccessibilityCountProvider.itemCount:()I" in callback, (
    "controller does not invoke the primitive accessibility count provider"
)
PY

GRADLE_BIN="${GRADLE_BIN}" "${MODEL_READER}" \
  "${ANDROID_DIR}" profileDebug

APK="${ANDROID_DIR}/app/build/outputs/apk/standard/debug/app-standard-debug.apk"
NATIVE_DIR="${ANDROID_DIR}/app/build/intermediates/stripped_native_libs/standardDebug/stripStandardDebugDebugSymbols/out/lib/arm64-v8a"
NATIVE_LIB="${NATIVE_DIR}/libpine_native_bridge_sample.so"
PROFILE_NATIVE_LIB="${ANDROID_DIR}/app/build/intermediates/stripped_native_libs/profileDebug/stripProfileDebugDebugSymbols/out/lib/arm64-v8a/libpine_native_bridge_sample.so"
NATIVE_LIB_COUNT="$(find "${NATIVE_DIR}" -maxdepth 1 -name 'libpine_native_bridge_sample.so' -type f | wc -l | tr -d '[:space:]')"
[[ "${NATIVE_LIB_COUNT}" -eq 1 && -f "${NATIVE_LIB}" && -f "${PROFILE_NATIVE_LIB}" && -f "${APK}" ]] || {
  echo "expected one authoritative standard arm64 native bridge and APK" >&2
  exit 1
}
APK_NATIVE_LIB="${WORK_DIR}/libpine_native_bridge_sample.so"
unzip -p "${APK}" lib/arm64-v8a/libpine_native_bridge_sample.so >"${APK_NATIVE_LIB}"
cmp -s "${NATIVE_LIB}" "${APK_NATIVE_LIB}" || {
  echo "standard APK native bridge differs from the stripped build artifact" >&2
  exit 1
}

LLVM_NM_PATH="$(find "${ANDROID_HOME:-${HOME}/Library/Android/sdk}/ndk" -path '*/bin/llvm-nm' -type f | sort -V | tail -1)"
NDK_BIN="$(dirname "${LLVM_NM_PATH}")"
LLVM_NM="${LLVM_NM_PATH}"
LLVM_OBJDUMP="${NDK_BIN}/llvm-objdump"
[[ -x "${LLVM_NM}" && -x "${LLVM_OBJDUMP}" ]] || {
  echo "Android NDK llvm tools not found" >&2
  exit 1
}

DRAW_SYMBOL="Java_dev_pine_sample_PineNativeRendererSample_drawVisible"
PROFILE_DRAW_SYMBOL="Java_dev_pine_sample_PineNativeRendererSample_drawVisibleProfiled"
PROFILE_PREPARE_SYMBOL="Java_dev_pine_sample_PineNativeProfileClock_nativePrepareProfileRecorder"
"${LLVM_NM}" -D "${NATIVE_LIB}" | grep -F "${DRAW_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" \
  | grep -F "${PROFILE_DRAW_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" | grep -F "${PROFILE_PREPARE_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" \
  | grep -F 'Java_dev_pine_sample_PineNativeProfileClock_nativeNowNs' >/dev/null
"${LLVM_NM}" -D -u "${PROFILE_NATIVE_LIB}" | grep -F 'clock_gettime' >/dev/null || {
  echo "profile native bridge does not contain monotonic clock timing" >&2
  exit 1
}
if "${LLVM_NM}" -D -u "${NATIVE_LIB}" | grep -E 'clock_gettime|profile' >/dev/null; then
  echo "standard native bridge contains profile or clock dependency" >&2
  exit 1
fi
if strings "${NATIVE_LIB}" | grep -E 'PINE_NATIVE_PROFILE|PineNativeProfile|profiledDrawVisible|profile sink|profile branch' >/dev/null; then
  echo "standard native bridge contains a profile marker" >&2
  exit 1
fi

DISASSEMBLY="$("${LLVM_OBJDUMP}" -d --disassemble-symbols="${DRAW_SYMBOL}" "${NATIVE_LIB}")"
"${LLVM_NM}" -D -u "${NATIVE_LIB}" \
  | grep -F 'pine_visible_chunks_write_records' >/dev/null || {
  echo "ordinary native bridge does not link the visible lookup ABI" >&2
  exit 1
}
for callback_name in drawTextRun drawRuby drawInlineAtom drawImage; do
  strings "${NATIVE_LIB}" | grep -Fx "${callback_name}" >/dev/null || {
    echo "ordinary draw JNI callback contract is missing ${callback_name}" >&2
    exit 1
  }
done
if grep -E 'draw_visible_impl|timing_helper|profile_sink|profiled|PineNativeProfile' <<<"${DISASSEMBLY}" >/dev/null; then
  echo "ordinary draw JNI delegates through forbidden profile/helper logic" >&2
  exit 1
fi

"${LLVM_NM}" -D -u "${PROFILE_NATIVE_LIB}" \
  | grep -F 'pine_visible_chunks_write_records' >/dev/null || {
  echo "profile native bridge does not link the visible lookup ABI" >&2
  exit 1
}
python3 - "${ANDROID_DIR}/app/src/main/cpp/pine_native_bridge_sample.cpp" <<'PY'
import pathlib
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
draw_impl = source.split(
    "static inline __attribute__((always_inline)) jint draw_visible_impl(", 1
)[1].split(
    'extern "C" JNIEXPORT jint JNICALL\nJava_dev_pine_sample_PineNativeRendererSample_drawVisible(',
    1,
)[0]
assert "pine_visible_chunks_write_records" in draw_impl
assert "ensure_sink_methods" in draw_impl
assert "monotonic_now_ns" in draw_impl
assert source.count("env->GetObjectClass(sink)") >= 2
assert source.count("env->GetMethodID(local_class") >= 4
ordinary_draw = source.split(
    "Java_dev_pine_sample_PineNativeRendererSample_drawVisible(", 1
)[1].split(
    "Java_dev_pine_sample_PineNativeRendererSample_actionAtNative(", 1
)[0]
assert "draw_visible_impl" in ordinary_draw
draw = source.split(
    "Java_dev_pine_sample_PineNativeRendererSample_drawVisibleProfiled(", 1
)[1].split("static bool prepare_profile_recorder", 1)[0]
assert "JniDrawProfileSink" in draw
assert "draw_visible_impl" in draw
assert "GetObjectClass" not in draw, "profile draw entry performs recorder class lookup"
assert "GetMethodID" not in draw, "profile draw entry performs recorder method lookup"
prepare = source.split("static bool prepare_profile_recorder", 1)[1].split(
    'extern "C" JNIEXPORT void JNICALL', 1
)[0]
assert "GetObjectClass(recorder)" in prepare
assert 'GetMethodID(local_class, "recordVisibleLookupOffsetCode", "(JJ)I")' in prepare
PY

echo "Android native profile boundaries passed"
