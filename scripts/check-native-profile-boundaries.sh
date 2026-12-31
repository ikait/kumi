#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python3 "${ROOT_DIR}/scripts/check-native-profile-source-contract.py" --root "${ROOT_DIR}"
ANDROID_DIR="${ROOT_DIR}/examples/native/android"
STANDARD_PROBE="${ANDROID_DIR}/app/src/standard/java/dev/kumi/sample/KumiNativeProfileProbe.kt"
PROFILE_PROBE="${ANDROID_DIR}/app/src/profile/java/dev/kumi/sample/KumiNativeProfileProbe.kt"
STANDARD_RENDERER="${ANDROID_DIR}/app/src/standard/java/dev/kumi/KumiNativeRenderer.kt"
PROFILE_RENDERER="${ANDROID_DIR}/app/src/profile/java/dev/kumi/KumiNativeRenderer.kt"
STANDARD_VIEW="${ANDROID_DIR}/app/src/standard/java/dev/kumi/KumiNativeTextView.kt"
PROFILE_VIEW="${ANDROID_DIR}/app/src/profile/java/dev/kumi/KumiNativeTextView.kt"
MODEL_CHECK="${ROOT_DIR}/scripts/AndroidDefaultVariantModelCheck.java"
MODEL_READER="${ROOT_DIR}/scripts/read-android-build-model.sh"
PROFILE_TEST="${ANDROID_DIR}/app/src/androidTestProfile/java/dev/kumi/sample/KumiNativeProfileTest.kt"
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
    '"dev.kumi.KumiNativeTextView", "drawVerticalText"',
    '"dev.kumi.KumiVerticalTextLayout", "create"',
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
import re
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


def drop_profile_imports(source):
    # 計測用のコードは別のパッケージにあるため、計測版だけが import する。
    return "".join(
        line
        for line in source.splitlines(keepends=True)
        if not re.match(r"import dev\.kumi\.sample\.(?:kumiProfile|KumiNativeProfile)\w*$", line)
    )


def normalize_renderer(source):
    source = drop_profile_imports(source)
    source = replace_count(
        source,
        "): FloatArray = kumiProfileHostShapeRun {",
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
    source = drop_profile_imports(source)
    source = replace_count(
        source,
        "            kumiProfilePrepareLayout(candidateLayoutHandle)\n",
        "",
    )
    for opening, first_prefix in (
        ("            candidateLayoutHandle = kumiProfileCoreRelayout {", "candidateLayoutHandle = "),
        ("        kumiProfileViewDraw {", None),
        ("        kumiProfileViewportUpdate {", None),
        ("                kumiProfileAccessibilityExtraction {", None),
        ("                kumiProfileAccessibilityCacheUpdate {", None),
    ):
        source = unwrap_nested(source, opening, first_prefix)
    for old, new, count in (
        ("        get() = kumiProfileAccessibilityAccessor {", "        get() {", 1),
        ("    ) = kumiProfileDrawTextRun {", "    ) {", 1),
        ("    ) = kumiProfileDrawImage {", "    ) {", 1),
        ("return@kumiProfileDrawTextRun", "return", 1),
        ("return@kumiProfileDrawImage", "return", 1),
        ("return@kumiProfileViewDraw", "return", 2),
    ):
        source = replace_count(source, old, new, count)
    return replace_count(
        source,
        "            accessibilityItems\n",
        "            return accessibilityItems\n",
    )


def assert_source_parity(standard, profile, normalizer, name):
    normalized = normalizer(profile)
    assert "kumiProfile" not in normalized, f"unrecognized profile wrapper remains in {name}"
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
  "-PkumiFfiLibDir=${ROOT_DIR}/dist/android/jniLibs" >/dev/null

CLASS_DIR="${ANDROID_DIR}/app/build/tmp/kotlin-classes/standardDebug"
PROFILE_CLASS_DIR="${ANDROID_DIR}/app/build/tmp/kotlin-classes/profileDebug"
[[ -d "${CLASS_DIR}" && -d "${PROFILE_CLASS_DIR}" ]] || {
  echo "missing Android Kotlin classes" >&2
  exit 1
}
if find "${CLASS_DIR}" -type f \
  -name 'KumiNativeProfile*.class' \
  ! -name 'KumiNativeProfileProbe.class' \
  ! -name 'KumiNativeProfileLaunch.class' \
  | grep . >/dev/null; then
  echo "standard Kotlin output contains profile-only contract classes" >&2
  exit 1
fi

CURRENT_JAVAP="${WORK_DIR}/current.javap"
for variant in standardDebug profileDebug; do
  variant_class_dir="${ANDROID_DIR}/app/build/tmp/kotlin-classes/${variant}"
  # standard にだけ含まれる SDK の表示部品は、比較の対象から外す。
  (cd "${variant_class_dir}" && find dev/kumi -type f -name '*.class') \
    | sed 's#/#.#g; s/\.class$//' \
    | grep -E '^dev\.kumi\.(sample\.|KumiNative|KumiVertical|KumiProportional|Native|CheckedULongCounter|PositiveVirtualIdAllocator)' \
    | sort >"${WORK_DIR}/${variant}.all-classes"
  if [[ "${variant}" == "profileDebug" ]]; then
    grep -Ev '^dev\.kumi\.sample\.KumiNativeProfile' \
      "${WORK_DIR}/${variant}.all-classes" >"${WORK_DIR}/${variant}.common-classes"
    grep -E '^dev\.kumi\.sample\.KumiNativeProfile(Probe|Launch)$' \
      "${WORK_DIR}/${variant}.all-classes" >>"${WORK_DIR}/${variant}.common-classes"
    sort -o "${WORK_DIR}/${variant}.common-classes" \
      "${WORK_DIR}/${variant}.common-classes"
  else
    cp "${WORK_DIR}/${variant}.all-classes" "${WORK_DIR}/${variant}.common-classes"
  fi
  grep -E '^dev\.kumi\.(KumiNative(Renderer|TextView)|PositiveVirtualIdAllocator)' \
    "${WORK_DIR}/${variant}.all-classes" >"${WORK_DIR}/${variant}.classes"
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
    "dev.kumi.sample.KumiNativeProfileAccessibility",
    "dev.kumi.sample.KumiNativeProfileAccessibilityBuffer",
    "dev.kumi.sample.KumiNativeProfileAccessibilityCountProvider",
    "dev.kumi.sample.KumiNativeProfileAtomicWriter",
    "dev.kumi.sample.KumiNativeProfileAtomicWriter$Operations",
    "dev.kumi.sample.KumiNativeProfileBaselineEligibility",
    "dev.kumi.sample.KumiNativeProfileBufferCapacities",
    "dev.kumi.sample.KumiNativeProfileBuild",
    "dev.kumi.sample.KumiNativeProfileBuildMetadata",
    "dev.kumi.sample.KumiNativeProfileCadenceEstimate",
    "dev.kumi.sample.KumiNativeProfileClock",
    "dev.kumi.sample.KumiNativeProfileConfiguration",
    "dev.kumi.sample.KumiNativeProfileConfiguration$Companion",
    "dev.kumi.sample.KumiNativeProfileConfigurationObservation",
    "dev.kumi.sample.KumiNativeProfileContractKt",
    "dev.kumi.sample.KumiNativeProfileController",
    "dev.kumi.sample.KumiNativeProfileController$Companion",
    "dev.kumi.sample.KumiNativeProfileController$Counters",
    "dev.kumi.sample.KumiNativeProfileController$WhenMappings",
    "dev.kumi.sample.KumiNativeProfileCounters",
    "dev.kumi.sample.KumiNativeProfileDisplay",
    "dev.kumi.sample.KumiNativeProfileDoubleBuffer",
    "dev.kumi.sample.KumiNativeProfileEnvironment",
    "dev.kumi.sample.KumiNativeProfileEnvironmentObservation",
    "dev.kumi.sample.KumiNativeProfileError",
    "dev.kumi.sample.KumiNativeProfileFailureChannel",
    "dev.kumi.sample.KumiNativeProfileFailureListener",
    "dev.kumi.sample.KumiNativeProfileFailureMinimumData",
    "dev.kumi.sample.KumiNativeProfileFailureStage",
    "dev.kumi.sample.KumiNativeProfileFixture",
    "dev.kumi.sample.KumiNativeProfileFootprint",
    "dev.kumi.sample.KumiNativeProfileInvariantValues",
    "dev.kumi.sample.KumiNativeProfileInvariants",
    "dev.kumi.sample.KumiNativeProfileJSON",
    "dev.kumi.sample.KumiNativeProfileKind",
    "dev.kumi.sample.KumiNativeProfileLaunchConfiguration",
    "dev.kumi.sample.KumiNativeProfileLongBuffer",
    "dev.kumi.sample.KumiNativeProfileMetadata",
    "dev.kumi.sample.KumiNativeProfileMetadataProvider",
    "dev.kumi.sample.KumiNativeProfileMissedEstimateUnavailableReason",
    "dev.kumi.sample.KumiNativeProfileOutput",
    "dev.kumi.sample.KumiNativeProfileOutput$androidOperations$4",
    "dev.kumi.sample.KumiNativeProfilePlatform",
    "dev.kumi.sample.KumiNativeProfilePlatformName",
    "dev.kumi.sample.KumiNativeProfileQuarterCounter",
    "dev.kumi.sample.KumiNativeProfileRecorder",
    "dev.kumi.sample.KumiNativeProfileRecorder$Companion",
    "dev.kumi.sample.KumiNativeProfileRecorderState",
    "dev.kumi.sample.KumiNativeProfileSampleResult",
    "dev.kumi.sample.KumiNativeProfileReportedInvariants",
    "dev.kumi.sample.KumiNativeProfileRequestedFrameRateRangeHz",
    "dev.kumi.sample.KumiNativeProfileResult",
    "dev.kumi.sample.KumiNativeProfileScroll",
    "dev.kumi.sample.KumiNativeProfileSemanticValidator",
    "dev.kumi.sample.KumiNativeProfileSemanticValidator$WhenMappings",
    "dev.kumi.sample.KumiNativeProfileStatistics",
    "dev.kumi.sample.KumiNativeProfileStatus",
    "dev.kumi.sample.KumiNativeProfileSummaryMs",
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
    "dev.kumi.KumiNativeRenderer",
    "dev.kumi.KumiNativeRenderer$AccessibilityItem",
    "dev.kumi.KumiNativeRenderer$AccessibilitySink",
    "dev.kumi.KumiNativeRenderer$ActionSink",
    "dev.kumi.KumiNativeRenderer$AndroidPaintHostShaper",
    "dev.kumi.KumiNativeRenderer$DrawSink",
    "dev.kumi.KumiNativeRenderer$HostShaper",
    "dev.kumi.KumiNativeTextView",
    "dev.kumi.KumiNativeTextView$AccessibilityActionRecord",
    "dev.kumi.KumiNativeTextView$AccessibilityBuildSink",
    "dev.kumi.KumiNativeTextView$AccessibilityCachedNode",
    "dev.kumi.KumiNativeTextView$AccessibilityEventSink",
    "dev.kumi.KumiNativeTextView$AccessibilityExtractor",
    "dev.kumi.KumiNativeTextView$AccessibilityNodeKey",
    "dev.kumi.KumiNativeTextView$AccessibilityInteractionState",
    "dev.kumi.KumiNativeTextView$AccessibilityStateSnapshot",
    "dev.kumi.KumiNativeTextView$InstalledLayout",
    "dev.kumi.KumiNativeTextView$KumiAccessibilityNodeProvider",
    "dev.kumi.PositiveVirtualIdAllocator",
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
    "dev.kumi.KumiNativeRenderer",
    "dev.kumi.KumiNativeRenderer$AccessibilityItem",
    "dev.kumi.KumiNativeRenderer$AccessibilitySink",
    "dev.kumi.KumiNativeTextView",
    "dev.kumi.KumiNativeTextView$AccessibilityStateSnapshot",
    "dev.kumi.PositiveVirtualIdAllocator",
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
dev.kumi.KumiNativeTextView
dev.kumi.KumiNativeTextView$KumiAccessibilityNodeProvider
dev.kumi.KumiVerticalTextLayout
dev.kumi.KumiNativeScrollView
dev.kumi.KumiNativeRenderer$AndroidPaintHostShaper
EOF

python3 - "${CURRENT_JAVAP}" <<'PY'
import pathlib
import re
import sys
import hashlib

target_specs = (
    ("dev.kumi.KumiNativeTextView", "relayout", "()V"),
    ("dev.kumi.KumiNativeTextView", "relayoutForViewport", "(II)V"),
    ("dev.kumi.KumiNativeTextView", "installLayout", "(II)V"),
    ("dev.kumi.KumiNativeTextView", "onDraw", "(Landroid/graphics/Canvas;)V"),
    (
        "dev.kumi.KumiNativeTextView",
        "drawVerticalText",
        "(Landroid/graphics/Canvas;Ljava/lang/String;Ljava/lang/String;FFFFFI)V",
    ),
    ("dev.kumi.KumiNativeTextView", "getNativeAccessibilityItems", "()Ljava/util/List;"),
    (
        "dev.kumi.KumiNativeTextView",
        "drawTextRun",
        "(IILjava/lang/String;Ljava/lang/String;FFFFFFIFII)V",
    ),
    ("dev.kumi.KumiNativeTextView", "drawImage", "(IIIFFFFFF)V"),
    ("dev.kumi.KumiNativeTextView", "onViewportChanged$app_VARIANT", "(IIII)V"),
    ("dev.kumi.KumiNativeTextView", "ensureAccessibilityItemsCurrent", "()V"),
    (
        "dev.kumi.KumiNativeTextView",
        "recordVisibleRect",
        "(Landroid/graphics/Rect;Z)V",
    ),
    ("dev.kumi.KumiNativeTextView", "recordVisibleRect", "(IIIIZ)V"),
    (
        "dev.kumi.KumiNativeTextView$KumiAccessibilityNodeProvider",
        "createAccessibilityNodeInfo",
        "(I)Landroid/view/accessibility/AccessibilityNodeInfo;",
    ),
    (
        "dev.kumi.KumiNativeTextView$KumiAccessibilityNodeProvider",
        "performAction",
        "(IILandroid/os/Bundle;)Z",
    ),
    (
        "dev.kumi.KumiNativeTextView$KumiAccessibilityNodeProvider",
        "findFocus",
        "(I)Landroid/view/accessibility/AccessibilityNodeInfo;",
    ),
    ("dev.kumi.KumiNativeScrollView", "onScrollChanged", "(IIII)V"),
    ("dev.kumi.KumiNativeScrollView", "relayoutTextView", "()V"),
    (
        "dev.kumi.KumiVerticalTextLayout",
        "create",
        "(Ljava/lang/String;FLandroid/graphics/Paint;Landroid/graphics/Paint;)Ldev/kumi/KumiVerticalRunLayout;",
    ),
    (
        "dev.kumi.KumiNativeRenderer$AndroidPaintHostShaper",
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
    ("dev.kumi.KumiNativeTextView", "relayout",
     "()V"):
        "0bc726ff047a4cba7d0821d10050d5ac0a79d724ae8ee4b734f4d52d21edbd9e",
    ("dev.kumi.KumiNativeTextView", "relayoutForViewport",
     "(II)V"):
        "7db8d7e3005874f3ceba97fe3d64bd71fe48fe5841432c63069d3d7bdfb95e66",
    ("dev.kumi.KumiNativeTextView", "installLayout",
     "(II)V"):
        "378ff39b2bc910617e8373dc1e62f24296d78f24900138186b36019ef269bc35",
    ("dev.kumi.KumiNativeTextView", "onDraw",
     "(Landroid/graphics/Canvas;)V"):
        "43f8124d2a72ba263ab12cc318ee6d6567c845b64b9a5ebce0f04d6fa02e9726",
    ("dev.kumi.KumiNativeTextView", "drawVerticalText",
     "(Landroid/graphics/Canvas;Ljava/lang/String;Ljava/lang/String;FFFFFI)V"):
        "908396276f9e205e4bdb952275edc511c6809e3c4860cf6d89dcde7e11fe9607",
    ("dev.kumi.KumiNativeTextView", "getNativeAccessibilityItems",
     "()Ljava/util/List;"):
        "cc3f8b09a859608df33f37d208a1a8d0b15270b9613fbdd0780c838fb779de8d",
    ("dev.kumi.KumiNativeTextView", "drawTextRun",
     "(IILjava/lang/String;Ljava/lang/String;FFFFFFIFII)V"):
        "01fd56f1191b60d0fb6b340e5617a1ab489dba933bbc3eb8ee5d3f0ff515f6c3",
    ("dev.kumi.KumiNativeTextView", "drawImage",
     "(IIIFFFFFF)V"):
        "4a01b10e8f13dc9309b4e8bb3e1cc6bb0645628c02615b8bc35d714e2c697e97",
    ("dev.kumi.KumiNativeTextView", "onViewportChanged$app_VARIANT",
     "(IIII)V"):
        "d2403a8629517d6f8b1a6a6c53ed2e48ba468f33200474aef2fbbdfcaa3e9364",
    ("dev.kumi.KumiNativeTextView", "recordVisibleRect",
     "(Landroid/graphics/Rect;Z)V"):
        "89b3f4adb74f8ca9458a2a6bf33717588d855ad94bfa78d4ed2b92ff2b6a7d8f",
    ("dev.kumi.KumiNativeTextView", "recordVisibleRect",
     "(IIIIZ)V"):
        "75502ad0287d989c2c9fdec4912c3f85a269f964960cec3b77a9e859f2b2e88a",
    ("dev.kumi.KumiNativeScrollView", "onScrollChanged",
     "(IIII)V"):
        "d1acc950fe9a1d8c4785f75adec4550cd4d5d56ecbc7f7f9ffb599bdec24b0a5",
    ("dev.kumi.KumiNativeScrollView", "relayoutTextView",
     "()V"):
        "4857a85cea3ea180f642cc4f81c0ccd38e9fc7f162bae3d03a01f1b9f9ba0f39",
    ("dev.kumi.KumiVerticalTextLayout", "create",
     "(Ljava/lang/String;FLandroid/graphics/Paint;Landroid/graphics/Paint;)Ldev/kumi/KumiVerticalRunLayout;"):
        "723b47c37a1c38e8987a00b5d9fe6fa38e456e82b5de3f43ce07f8aa3c04d06f",
    ("dev.kumi.KumiNativeRenderer$AndroidPaintHostShaper", "shapeRun",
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
    "KumiNativeProfileProbe",
    "System.nanoTime",
    "kotlin/jvm/functions/Function0",
    "KumiNativeProfileRecorder",
    "KumiNativeProfileController",
    "KUMI_NATIVE_PROFILE",
    "$Lambda$",
)
for spec, body in current.items():
    for marker in forbidden:
        assert all(marker not in instruction for instruction in body), (
            f"standard target bytecode contains {marker}: {spec}"
        )

on_draw = current[(
    "dev.kumi.KumiNativeTextView",
    "onDraw",
    "(Landroid/graphics/Canvas;)V",
)]
assert any("KumiNativeRenderer.drawVisible" in line for line in on_draw), (
    "KumiNativeTextView.onDraw must directly call KumiNativeRenderer.drawVisible"
)
PY

RECORDER_JAVAP="${WORK_DIR}/recorder.javap"
javap -classpath "${PROFILE_CLASS_DIR}" -c -p -s \
  dev.kumi.sample.KumiNativeProfileRecorder >"${RECORDER_JAVAP}"
CONTROLLER_JAVAP="${WORK_DIR}/controller.javap"
javap -classpath "${PROFILE_CLASS_DIR}" -c -p -s \
  dev.kumi.sample.KumiNativeProfileController >"${CONTROLLER_JAVAP}"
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
assert "KumiNativeProfileAccessibilityCountProvider.itemCount:()I" in callback, (
    "controller does not invoke the primitive accessibility count provider"
)
PY

GRADLE_BIN="${GRADLE_BIN}" "${MODEL_READER}" \
  "${ANDROID_DIR}" profileDebug

APK="${ANDROID_DIR}/app/build/outputs/apk/standard/debug/app-standard-debug.apk"
NATIVE_DIR="${ANDROID_DIR}/app/build/intermediates/stripped_native_libs/standardDebug/stripStandardDebugDebugSymbols/out/lib/arm64-v8a"
NATIVE_LIB="${NATIVE_DIR}/libkumi_native_bridge_sample.so"
PROFILE_NATIVE_LIB="${ANDROID_DIR}/app/build/intermediates/stripped_native_libs/profileDebug/stripProfileDebugDebugSymbols/out/lib/arm64-v8a/libkumi_native_bridge_sample.so"
NATIVE_LIB_COUNT="$(find "${NATIVE_DIR}" -maxdepth 1 -name 'libkumi_native_bridge_sample.so' -type f | wc -l | tr -d '[:space:]')"
[[ "${NATIVE_LIB_COUNT}" -eq 1 && -f "${NATIVE_LIB}" && -f "${PROFILE_NATIVE_LIB}" && -f "${APK}" ]] || {
  echo "expected one authoritative standard arm64 native bridge and APK" >&2
  exit 1
}
APK_NATIVE_LIB="${WORK_DIR}/libkumi_native_bridge_sample.so"
unzip -p "${APK}" lib/arm64-v8a/libkumi_native_bridge_sample.so >"${APK_NATIVE_LIB}"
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

DRAW_SYMBOL="Java_dev_kumi_KumiNativeRenderer_drawVisible"
PROFILE_DRAW_SYMBOL="Java_dev_kumi_KumiNativeRenderer_drawVisibleProfiled"
PROFILE_PREPARE_SYMBOL="Java_dev_kumi_sample_KumiNativeProfileClock_nativePrepareProfileRecorder"
"${LLVM_NM}" -D "${NATIVE_LIB}" | grep -F "${DRAW_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" \
  | grep -F "${PROFILE_DRAW_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" | grep -F "${PROFILE_PREPARE_SYMBOL}" >/dev/null
"${LLVM_NM}" -D "${PROFILE_NATIVE_LIB}" \
  | grep -F 'Java_dev_kumi_sample_KumiNativeProfileClock_nativeNowNs' >/dev/null
"${LLVM_NM}" -D -u "${PROFILE_NATIVE_LIB}" | grep -F 'clock_gettime' >/dev/null || {
  echo "profile native bridge does not contain monotonic clock timing" >&2
  exit 1
}
if "${LLVM_NM}" -D -u "${NATIVE_LIB}" | grep -E 'clock_gettime|profile' >/dev/null; then
  echo "standard native bridge contains profile or clock dependency" >&2
  exit 1
fi
if strings "${NATIVE_LIB}" | grep -E 'KUMI_NATIVE_PROFILE|KumiNativeProfile|profiledDrawVisible|profile sink|profile branch' >/dev/null; then
  echo "standard native bridge contains a profile marker" >&2
  exit 1
fi

DISASSEMBLY="$("${LLVM_OBJDUMP}" -d --disassemble-symbols="${DRAW_SYMBOL}" "${NATIVE_LIB}")"
"${LLVM_NM}" -D -u "${NATIVE_LIB}" \
  | grep -F 'kumi_visible_chunks_write_records' >/dev/null || {
  echo "ordinary native bridge does not link the visible lookup ABI" >&2
  exit 1
}
for callback_name in drawTextRun drawRuby drawInlineAtom drawImage; do
  strings "${NATIVE_LIB}" | grep -Fx "${callback_name}" >/dev/null || {
    echo "ordinary draw JNI callback contract is missing ${callback_name}" >&2
    exit 1
  }
done
if grep -E 'draw_visible_impl|timing_helper|profile_sink|profiled|KumiNativeProfile' <<<"${DISASSEMBLY}" >/dev/null; then
  echo "ordinary draw JNI delegates through forbidden profile/helper logic" >&2
  exit 1
fi

"${LLVM_NM}" -D -u "${PROFILE_NATIVE_LIB}" \
  | grep -F 'kumi_visible_chunks_write_records' >/dev/null || {
  echo "profile native bridge does not link the visible lookup ABI" >&2
  exit 1
}
python3 - "${ANDROID_DIR}/app/src/main/cpp/kumi_native_bridge_sample.cpp" <<'PY'
import pathlib
import sys

source = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
draw_impl = source.split(
    "static inline __attribute__((always_inline)) jint draw_visible_impl(", 1
)[1].split(
    'extern "C" JNIEXPORT jint JNICALL\nJava_dev_kumi_KumiNativeRenderer_drawVisible(',
    1,
)[0]
assert "kumi_visible_chunks_write_records" in draw_impl
assert "ensure_sink_methods" in draw_impl
assert "monotonic_now_ns" in draw_impl
assert source.count("env->GetObjectClass(sink)") >= 2
assert source.count("env->GetMethodID(local_class") >= 4
ordinary_draw = source.split(
    "Java_dev_kumi_KumiNativeRenderer_drawVisible(", 1
)[1].split(
    "Java_dev_kumi_KumiNativeRenderer_actionAtNative(", 1
)[0]
assert "draw_visible_impl" in ordinary_draw
draw = source.split(
    "Java_dev_kumi_KumiNativeRenderer_drawVisibleProfiled(", 1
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
