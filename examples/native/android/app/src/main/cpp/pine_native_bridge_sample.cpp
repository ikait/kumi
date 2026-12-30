#include <jni.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <exception>
#include <limits>
#include <memory>
#include <new>
#include <optional>
#include <string>
#include <type_traits>
#include <unordered_map>
#include <utility>
#include <vector>

#if PINE_NATIVE_PROFILE
#include <atomic>
#include <mutex>
#include <time.h>
#endif

#include "pine_ffi.h"
#include "pine_utf8.h"

namespace {

constexpr uint32_t kOk = PINE_FFI_OK;
constexpr size_t kMaxAndroidAccessibilityRecordIndex =
    static_cast<size_t>(std::numeric_limits<jint>::max()) - 1;

void throw_java_exception_if_clear(JNIEnv *env,
                                   const char *class_name,
                                   const char *message) noexcept {
  if (env == nullptr || env->ExceptionCheck()) {
    return;
  }
  jclass exception = env->FindClass(class_name);
  const bool pending_find_exception = env->ExceptionCheck();
  if (exception == nullptr || pending_find_exception) {
    return;
  }
  env->ThrowNew(exception, message);
}

void throw_illegal_state(JNIEnv *env, const char *message) noexcept {
  throw_java_exception_if_clear(env, "java/lang/IllegalStateException", message);
}

void throw_illegal_argument(JNIEnv *env, const char *message) noexcept {
  throw_java_exception_if_clear(env, "java/lang/IllegalArgumentException", message);
}

void throw_out_of_memory(JNIEnv *env) noexcept {
  throw_java_exception_if_clear(env,
                                "java/lang/OutOfMemoryError",
                                "native decoded cache allocation failed");
}

void throw_native_runtime(JNIEnv *env) noexcept {
  throw_java_exception_if_clear(env,
                                "java/lang/RuntimeException",
                                "native renderer C++ boundary failed");
}

template <typename Result, typename Operation>
Result jni_exception_boundary(JNIEnv *env,
                              Result failure,
                              Operation &&operation) noexcept {
  try {
    return std::forward<Operation>(operation)();
  } catch (const std::bad_alloc &) {
    throw_out_of_memory(env);
  } catch (const std::exception &) {
    throw_native_runtime(env);
  } catch (...) {
    throw_native_runtime(env);
  }
  return failure;
}

bool checked_android_accessibility_record_index(size_t index, jint *converted) {
  if (index > kMaxAndroidAccessibilityRecordIndex) {
    return false;
  }
  *converted = static_cast<jint>(index);
  return true;
}

struct DrawSinkMethods {
  jclass sink_class = nullptr;
  jmethodID draw_text_run = nullptr;
  jmethodID draw_ruby = nullptr;
  jmethodID draw_inline_atom = nullptr;
  jmethodID draw_image = nullptr;
};

struct AccessibilitySinkMethods {
  jclass sink_class = nullptr;
  jmethodID record_accessibility_action = nullptr;
  jmethodID record_accessibility = nullptr;
};

enum class DrawProfileRecordResult : int32_t {
  kAccepted = 0,
  kOutsideMeasurement = 1,
  kTerminal = 2,
};

struct EmptyDrawProfileSink {
  static constexpr bool enabled = false;

  __attribute__((always_inline)) DrawProfileRecordResult record(uint64_t, uint64_t) const {
    return DrawProfileRecordResult::kAccepted;
  }
};

#if PINE_NATIVE_PROFILE
__attribute__((always_inline)) static inline uint64_t monotonic_now_ns() {
  timespec value{};
  if (clock_gettime(CLOCK_MONOTONIC, &value) != 0) {
    return 0;
  }
  return static_cast<uint64_t>(value.tv_sec) * 1000000000ULL +
         static_cast<uint64_t>(value.tv_nsec);
}

uint64_t g_profile_visible_buffer_resize_count = 0;
std::atomic<uint64_t> g_profile_recorder_lookup_count{0};

struct JniDrawProfileSink {
  static constexpr bool enabled = true;
  JNIEnv *env;
  jobject recorder;
  jmethodID record_visible_lookup;
  uint64_t measurement_origin_ns;

  __attribute__((always_inline)) DrawProfileRecordResult record(uint64_t start_ns,
                                                                uint64_t duration_ns) const {
    if (recorder == nullptr) {
      return DrawProfileRecordResult::kAccepted;
    }
    if (start_ns < measurement_origin_ns) {
      return DrawProfileRecordResult::kOutsideMeasurement;
    }
    const jint result = env->CallIntMethod(
        recorder,
        record_visible_lookup,
        pine::uint64_to_jlong(start_ns - measurement_origin_ns),
        pine::uint64_to_jlong(duration_ns));
    if (env->ExceptionCheck()) {
      return DrawProfileRecordResult::kTerminal;
    }
    if (result == static_cast<jint>(DrawProfileRecordResult::kAccepted)) {
      return DrawProfileRecordResult::kAccepted;
    }
    if (result == static_cast<jint>(DrawProfileRecordResult::kOutsideMeasurement)) {
      return DrawProfileRecordResult::kOutsideMeasurement;
    }
    return DrawProfileRecordResult::kTerminal;
  }
};
#endif

struct DecodedTextRecord {
  std::u16string text;
  std::u16string font_family;
};

struct DecodedAction {
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  uint32_t action_kind;
  std::u16string payload;
  pine::ActionDescriptor source_descriptor;
};

struct NativeLayoutHandle {
  PineNativeLayout layout{};
  bool owns_layout = false;
  std::vector<DecodedTextRecord> text_runs;
  std::vector<DecodedTextRecord> ruby;
  std::vector<DecodedTextRecord> inline_atoms;
  std::vector<std::u16string> accessibility_labels;
  std::unordered_map<uint64_t, DecodedAction> actions;
  std::vector<size_t> payload_draw_counts;
  std::vector<PineVisibleChunkRecord> visible;
  size_t visible_buffer_resize_count = 0;
  int32_t last_visible_chunk_start_index = -1;
  int32_t last_visible_chunk_end_index = -1;
  size_t last_visible_payload_slice_count = 0;
  size_t last_visible_payload_source_match_count = 0;
  size_t last_visible_payload_source_mismatch_count = 0;
  DrawSinkMethods sink_methods;
  AccessibilitySinkMethods accessibility_sink_methods;
#if PINE_NATIVE_PROFILE
  std::mutex profile_recorder_mutex;
  jclass profile_recorder_class = nullptr;
  jmethodID record_visible_lookup = nullptr;
#endif

  ~NativeLayoutHandle() noexcept {
    if (owns_layout) {
      pine_native_layout_free(layout);
    }
  }

  NativeLayoutHandle() = default;
  NativeLayoutHandle(const NativeLayoutHandle &) = delete;
  NativeLayoutHandle &operator=(const NativeLayoutHandle &) = delete;
};

struct HostShaperContext {
  JNIEnv *env;
  jobject shaper;
  jmethodID shape_run;
  bool failed = false;
};

__attribute__((always_inline)) inline bool ensure_sink_methods(JNIEnv *env,
                                                               NativeLayoutHandle *handle,
                                                               jobject sink);
void clear_sink_methods(JNIEnv *env, DrawSinkMethods *methods);
bool ensure_accessibility_sink_methods(JNIEnv *env, NativeLayoutHandle *handle, jobject sink);
void clear_accessibility_sink_methods(JNIEnv *env, AccessibilitySinkMethods *methods);

uint32_t next_codepoint(const uint8_t *bytes, size_t length, size_t *offset) {
  const uint8_t first = bytes[*offset];
  if (first < 0x80) {
    *offset += 1;
    return first;
  }
  if ((first & 0xE0) == 0xC0 && length - *offset >= 2) {
    const uint32_t codepoint = ((first & 0x1F) << 6) | (bytes[*offset + 1] & 0x3F);
    *offset += 2;
    return codepoint;
  }
  if ((first & 0xF0) == 0xE0 && length - *offset >= 3) {
    const uint32_t codepoint = ((first & 0x0F) << 12) |
                               ((bytes[*offset + 1] & 0x3F) << 6) |
                               (bytes[*offset + 2] & 0x3F);
    *offset += 3;
    return codepoint;
  }
  if ((first & 0xF8) == 0xF0 && length - *offset >= 4) {
    const uint32_t codepoint = ((first & 0x07) << 18) |
                               ((bytes[*offset + 1] & 0x3F) << 12) |
                               ((bytes[*offset + 2] & 0x3F) << 6) |
                               (bytes[*offset + 3] & 0x3F);
    *offset += 4;
    return codepoint;
  }
  *offset += 1;
  return 0xFFFD;
}

size_t fallback_shape_run_impl(PineShapeRunRequest request,
                               PineGlyphMetrics *glyphs,
                               size_t glyphs_capacity) {
  if (!pine::decode_utf8(request.text_ptr, request.text_len)) {
    return 0;
  }
  if (request.char_count > glyphs_capacity) {
    return request.char_count;
  }
  if (glyphs == nullptr) {
    return 0;
  }

  size_t offset = 0;
  size_t cluster = 0;
  while (offset < request.text_len && cluster < request.char_count) {
    const uint32_t codepoint = next_codepoint(request.text_ptr, request.text_len, &offset);
    const bool is_ascii = codepoint < 0x80;
    glyphs[cluster] = PineGlyphMetrics{
        codepoint,
        request.font_size * (is_ascii ? 0.55F : 1.0F),
        0.0F,
        0.0F,
        static_cast<uint32_t>(cluster),
        0.0F,
        0.0F,
    };
    cluster += 1;
  }
  return cluster;
}

size_t fallback_shape_run(PineShapeRunRequest request,
                          PineGlyphMetrics *glyphs,
                          size_t glyphs_capacity,
                          void *user_data) noexcept {
  auto *context = static_cast<HostShaperContext *>(user_data);
  if (context != nullptr &&
      (context->failed || (context->env != nullptr && context->env->ExceptionCheck()))) {
    context->failed = true;
    return 0;
  }
  try {
    return fallback_shape_run_impl(request, glyphs, glyphs_capacity);
  } catch (const std::bad_alloc &) {
    if (context != nullptr) {
      context->failed = true;
      throw_out_of_memory(context->env);
    }
  } catch (const std::exception &) {
    if (context != nullptr) {
      context->failed = true;
      throw_native_runtime(context->env);
    }
  } catch (...) {
    if (context != nullptr) {
      context->failed = true;
      throw_native_runtime(context->env);
    }
  }
  return 0;
}

bool new_java_string_checked(JNIEnv *env,
                             const std::u16string &value,
                             jstring *result) {
  if (result == nullptr) {
    throw_native_runtime(env);
    return false;
  }
  *result = nullptr;
  if (!pine::fits_jni_string_length(value.size())) {
    throw_illegal_state(env, "decoded UTF-16 string exceeds JNI jsize range");
    return false;
  }
  *result = pine::new_java_string(env, value);
  const bool pending_exception = env->ExceptionCheck();
  if (*result == nullptr || pending_exception) {
    if (!pending_exception) {
      throw_out_of_memory(env);
    }
    return false;
  }
  return true;
}

// 詰めを求める段落だけで呼ぶ。文字ごとに、前と後ろから除く長さを em で受け取る。
template <typename Text>
bool read_proportional_trims(JNIEnv *env,
                             const HostShaperContext &context,
                             const PineShapeRunRequest &request,
                             const Text &decoded_text,
                             const Text &decoded_font_family,
                             PineGlyphMetrics *glyphs) {
  jclass cls = env->GetObjectClass(context.shaper);
  if (cls == nullptr || env->ExceptionCheck()) return false;
  jmethodID method = env->GetMethodID(
      cls, "proportionalTrims", "(Ljava/lang/String;Ljava/lang/String;II)[F");
  env->DeleteLocalRef(cls);
  if (method == nullptr || env->ExceptionCheck()) return false;
  jstring text = nullptr;
  jstring font_family = nullptr;
  if (!new_java_string_checked(env, decoded_text, &text) ||
      !new_java_string_checked(env, decoded_font_family, &font_family)) {
    return false;
  }
  auto trims = static_cast<jfloatArray>(env->CallObjectMethod(
      context.shaper, method, text, font_family, static_cast<jint>(request.font_weight),
      static_cast<jint>(request.writing_mode)));
  if (env->ExceptionCheck()) return false;
  env->DeleteLocalRef(text);
  env->DeleteLocalRef(font_family);
  // 詰めの情報を返さないホストでは、もとの字幅で組む。
  if (trims == nullptr) return true;
  const jsize len = env->GetArrayLength(trims);
  std::vector<jfloat> values(static_cast<size_t>(len));
  env->GetFloatArrayRegion(trims, 0, len, values.data());
  env->DeleteLocalRef(trims);
  if (env->ExceptionCheck() || values.size() / 2 != request.char_count || len % 2 != 0) {
    return !env->ExceptionCheck();
  }
  for (size_t i = 0; i < request.char_count; ++i) {
    glyphs[i].trim_start = values[2 * i] * request.font_size;
    glyphs[i].trim_end = values[2 * i + 1] * request.font_size;
  }
  return true;
}

size_t kotlin_shape_run_impl(PineShapeRunRequest request,
                             PineGlyphMetrics *glyphs,
                             size_t glyphs_capacity,
                             HostShaperContext *context) {
  if (context == nullptr || context->env == nullptr || context->shaper == nullptr ||
      context->shape_run == nullptr) {
    return fallback_shape_run_impl(request, glyphs, glyphs_capacity);
  }
  if (request.char_count > glyphs_capacity) {
    return request.char_count;
  }
  if (glyphs == nullptr) {
    return 0;
  }

  JNIEnv *env = context->env;
  if (context->failed || env->ExceptionCheck()) {
    context->failed = true;
    return 0;
  }
  const auto decoded_text = pine::decode_utf8(request.text_ptr, request.text_len);
  const auto decoded_font_family =
      pine::decode_utf8(request.font_family_ptr, request.font_family_len);
  if (!decoded_text || !decoded_font_family) {
    context->failed = true;
    return 0;
  }
  jstring text = nullptr;
  if (!new_java_string_checked(env, *decoded_text, &text)) {
    context->failed = true;
    return 0;
  }
  jstring font_family = nullptr;
  if (!new_java_string_checked(env, *decoded_font_family, &font_family)) {
    context->failed = true;
    return 0;
  }
  auto advances = static_cast<jfloatArray>(
      env->CallObjectMethod(context->shaper,
                            context->shape_run,
                            text,
                            font_family,
                            request.font_size,
                            static_cast<jint>(request.font_weight),
                            request.line_height,
                            static_cast<jint>(request.writing_mode)));
  if (env->ExceptionCheck()) {
    context->failed = true;
    return 0;
  }
  env->DeleteLocalRef(text);
  env->DeleteLocalRef(font_family);
  if (advances == nullptr) {
    context->failed = true;
    throw_native_runtime(env);
    return 0;
  }

  const size_t advances_len = static_cast<size_t>(env->GetArrayLength(advances));
  if (env->ExceptionCheck()) {
    context->failed = true;
    return 0;
  }
  if (advances_len > glyphs_capacity) {
    env->DeleteLocalRef(advances);
    return advances_len;
  }
  if (advances_len != request.char_count) {
    env->DeleteLocalRef(advances);
    return 0;
  }

  jboolean copied = false;
  jfloat *advance_values = env->GetFloatArrayElements(advances, &copied);
  const bool pending_exception = env->ExceptionCheck();
  if (advance_values == nullptr || pending_exception) {
    context->failed = true;
    if (!pending_exception) {
      throw_out_of_memory(env);
    }
    return 0;
  }

  size_t offset = 0;
  for (size_t cluster = 0; cluster < request.char_count; ++cluster) {
    const uint32_t codepoint = next_codepoint(request.text_ptr, request.text_len, &offset);
    glyphs[cluster] = PineGlyphMetrics{
        codepoint,
        advance_values[cluster],
        0.0F,
        0.0F,
        static_cast<uint32_t>(cluster),
        0.0F,
        0.0F,
    };
  }
  env->ReleaseFloatArrayElements(advances, advance_values, JNI_ABORT);
  if (env->ExceptionCheck()) {
    context->failed = true;
    return 0;
  }
  env->DeleteLocalRef(advances);
  if (request.proportional &&
      !read_proportional_trims(env, *context, request, *decoded_text, *decoded_font_family,
                               glyphs)) {
    context->failed = true;
    return 0;
  }
  return request.char_count;
}

size_t kotlin_shape_run(PineShapeRunRequest request,
                        PineGlyphMetrics *glyphs,
                        size_t glyphs_capacity,
                        void *user_data) noexcept {
  auto *context = static_cast<HostShaperContext *>(user_data);
  try {
    return kotlin_shape_run_impl(request, glyphs, glyphs_capacity, context);
  } catch (const std::bad_alloc &) {
    if (context != nullptr) {
      context->failed = true;
      throw_out_of_memory(context->env);
    }
  } catch (const std::exception &) {
    if (context != nullptr) {
      context->failed = true;
      throw_native_runtime(context->env);
    }
  } catch (...) {
    if (context != nullptr) {
      context->failed = true;
      throw_native_runtime(context->env);
    }
  }
  return 0;
}

__attribute__((always_inline)) inline bool ensure_sink_methods(JNIEnv *env,
                                                               NativeLayoutHandle *handle,
                                                               jobject sink) {
  if (handle == nullptr || sink == nullptr) {
    return false;
  }

  jclass local_class = env->GetObjectClass(sink);
  const bool pending_class_exception = env->ExceptionCheck();
  if (local_class == nullptr || pending_class_exception) {
    return false;
  }

  DrawSinkMethods &methods = handle->sink_methods;
  const bool matches_cached_class =
      methods.sink_class != nullptr && env->IsSameObject(local_class, methods.sink_class);
  if (env->ExceptionCheck()) {
    return false;
  }
  if (matches_cached_class) {
    env->DeleteLocalRef(local_class);
    return true;
  }

  const jmethodID draw_text_run =
      env->GetMethodID(local_class,
                       "drawTextRun",
                       "(IILjava/lang/String;Ljava/lang/String;FFFFFFIFII)V");
  const bool pending_text_method_exception = env->ExceptionCheck();
  if (draw_text_run == nullptr || pending_text_method_exception) {
    return false;
  }
  const jmethodID draw_ruby =
      env->GetMethodID(local_class,
                       "drawRuby",
                       "(IILjava/lang/String;Ljava/lang/String;FFFFFFFFFIFII)V");
  const bool pending_ruby_method_exception = env->ExceptionCheck();
  if (draw_ruby == nullptr || pending_ruby_method_exception) {
    return false;
  }
  const jmethodID draw_inline_atom =
      env->GetMethodID(local_class,
                       "drawInlineAtom",
                       "(IIILjava/lang/String;Ljava/lang/String;FFFFFIFII)V");
  const bool pending_inline_method_exception = env->ExceptionCheck();
  if (draw_inline_atom == nullptr || pending_inline_method_exception) {
    return false;
  }
  const jmethodID draw_image =
      env->GetMethodID(local_class, "drawImage", "(IIIFFFFFF)V");
  const bool pending_image_method_exception = env->ExceptionCheck();
  if (draw_image == nullptr || pending_image_method_exception) {
    return false;
  }

  jclass global_class = static_cast<jclass>(env->NewGlobalRef(local_class));
  const bool pending_global_class_exception = env->ExceptionCheck();
  if (global_class == nullptr || pending_global_class_exception) {
    return false;
  }
  env->DeleteLocalRef(local_class);
  clear_sink_methods(env, &methods);
  methods = DrawSinkMethods{
      global_class,
      draw_text_run,
      draw_ruby,
      draw_inline_atom,
      draw_image,
  };
  return true;
}

void clear_sink_methods(JNIEnv *env, DrawSinkMethods *methods) {
  if (methods == nullptr) {
    return;
  }
  if (methods->sink_class != nullptr) {
    env->DeleteGlobalRef(methods->sink_class);
  }
  *methods = DrawSinkMethods{};
}

bool ensure_accessibility_sink_methods(JNIEnv *env, NativeLayoutHandle *handle, jobject sink) {
  if (handle == nullptr || sink == nullptr) {
    return false;
  }
  jclass local_class = env->GetObjectClass(sink);
  const bool pending_class_exception = env->ExceptionCheck();
  if (local_class == nullptr || pending_class_exception) {
    return false;
  }
  AccessibilitySinkMethods &methods = handle->accessibility_sink_methods;
  const bool matches_cached_class =
      methods.sink_class != nullptr && env->IsSameObject(local_class, methods.sink_class);
  if (env->ExceptionCheck()) {
    return false;
  }
  if (matches_cached_class) {
    env->DeleteLocalRef(local_class);
    return true;
  }
  const jmethodID record_accessibility_action =
      env->GetMethodID(local_class,
                       "recordAccessibilityAction",
                       "(JJIIIILjava/lang/String;)V");
  const bool pending_action_method_exception = env->ExceptionCheck();
  if (record_accessibility_action == nullptr || pending_action_method_exception) {
    return false;
  }
  const jmethodID record_accessibility =
      env->GetMethodID(local_class,
                       "recordAccessibility",
                       "(IIIIIIIIFFFFLjava/lang/String;J)V");
  const bool pending_method_exception = env->ExceptionCheck();
  if (record_accessibility == nullptr || pending_method_exception) {
    return false;
  }
  jclass global_class = static_cast<jclass>(env->NewGlobalRef(local_class));
  const bool pending_global_class_exception = env->ExceptionCheck();
  if (global_class == nullptr || pending_global_class_exception) {
    return false;
  }
  env->DeleteLocalRef(local_class);
  clear_accessibility_sink_methods(env, &methods);
  methods = AccessibilitySinkMethods{
      global_class,
      record_accessibility_action,
      record_accessibility,
  };
  return true;
}

void clear_accessibility_sink_methods(JNIEnv *env, AccessibilitySinkMethods *methods) {
  if (methods == nullptr) {
    return;
  }
  if (methods->sink_class != nullptr) {
    env->DeleteGlobalRef(methods->sink_class);
  }
  *methods = AccessibilitySinkMethods{};
}

std::optional<std::u16string> decode_span(const uint8_t *base,
                                          size_t buffer_length,
                                          size_t offset,
                                          size_t length) {
  if (offset > buffer_length || length > buffer_length - offset ||
      (length != 0 && base == nullptr)) {
    return std::nullopt;
  }
  const uint8_t *span = length == 0 ? nullptr : base + offset;
  return pine::decode_utf8(span, length);
}

std::optional<pine::ActionSemantic> hit_semantic(uint32_t kind) {
  switch (kind) {
    case PINE_HIT_KIND_TEXT:
      return pine::ActionSemantic::kText;
    case PINE_HIT_KIND_IMAGE:
      return pine::ActionSemantic::kImage;
    case PINE_HIT_KIND_LINK:
      return pine::ActionSemantic::kLink;
    case PINE_HIT_KIND_NOTE:
      return pine::ActionSemantic::kNote;
    default:
      return std::nullopt;
  }
}

std::optional<pine::ActionSemantic> accessibility_semantic(uint32_t role) {
  switch (role) {
    case PINE_ACCESSIBILITY_ROLE_TEXT:
      return pine::ActionSemantic::kText;
    case PINE_ACCESSIBILITY_ROLE_IMAGE:
      return pine::ActionSemantic::kImage;
    case PINE_ACCESSIBILITY_ROLE_LINK:
      return pine::ActionSemantic::kLink;
    case PINE_ACCESSIBILITY_ROLE_NOTE:
      return pine::ActionSemantic::kNote;
    default:
      return std::nullopt;
  }
}

bool cache_action_descriptor(NativeLayoutHandle *handle,
                             const pine::ActionDescriptor &descriptor) {
  if (!pine::validate_action_descriptor(descriptor)) {
    return false;
  }
  if (descriptor.action_kind == PINE_ACTION_NONE) {
    return true;
  }

  const auto existing = handle->actions.find(descriptor.action_id);
  if (existing != handle->actions.end()) {
    return pine::validate_action_descriptor(descriptor,
                                            &existing->second.source_descriptor);
  }

  const auto payload = decode_span(descriptor.action_buffer,
                                   descriptor.action_buffer_length,
                                   descriptor.action_offset,
                                   descriptor.action_length);
  if (!payload || payload->empty() || !pine::fits_jni_string_length(payload->size())) {
    return false;
  }
  handle->actions.emplace(
      descriptor.action_id,
      DecodedAction{descriptor.section_id,
                    descriptor.source_start,
                    descriptor.source_end,
                    descriptor.action_kind,
                    *payload,
                    descriptor});
  return true;
}

pine::ChunkPayloadSpans payload_spans(const PineChunkPayloadRecord &payload,
                                      const PineNativeLayout &layout) {
  return pine::ChunkPayloadSpans{
      pine::RecordSpan{payload.text_run_offset, payload.text_run_len, layout.text_runs.len},
      pine::RecordSpan{payload.image_offset, payload.image_len, layout.images.len},
      pine::RecordSpan{payload.ruby_offset, payload.ruby_len, layout.ruby.len},
      pine::RecordSpan{payload.visual_offset, payload.visual_len, layout.visuals.len},
      pine::RecordSpan{payload.inline_atom_offset,
                       payload.inline_atom_len,
                       layout.inline_atoms.len},
      pine::RecordSpan{payload.accessibility_offset,
                       payload.accessibility_len,
                       layout.accessibility.len},
      pine::RecordSpan{payload.hit_region_offset,
                       payload.hit_region_len,
                       layout.hit_regions.len},
  };
}

bool validate_native_layout_structure(NativeLayoutHandle *handle) {
  if (handle == nullptr) {
    return false;
  }
  const PineNativeLayout &layout = handle->layout;
  if (!pine::validate_pointer_length(layout.chunks.records, layout.chunks.len) ||
      !pine::validate_pointer_length(layout.chunk_payloads.records,
                                     layout.chunk_payloads.len) ||
      !pine::validate_pointer_length(layout.text_runs.runs, layout.text_runs.len) ||
      !pine::validate_pointer_length(layout.images.images, layout.images.len) ||
      !pine::validate_pointer_length(layout.ruby.records, layout.ruby.len) ||
      !pine::validate_pointer_length(layout.visuals.records, layout.visuals.len) ||
      !pine::validate_pointer_length(layout.inline_atoms.records, layout.inline_atoms.len) ||
      !pine::validate_pointer_length(layout.accessibility.records, layout.accessibility.len) ||
      !pine::validate_pointer_length(layout.hit_regions.records, layout.hit_regions.len) ||
      !pine::validate_pointer_length(layout.text_runs.text_ptr, layout.text_runs.text_len) ||
      !pine::validate_pointer_length(layout.text_runs.font_family_ptr,
                                     layout.text_runs.font_family_len) ||
      !pine::validate_pointer_length(layout.ruby.text_ptr, layout.ruby.text_len) ||
      !pine::validate_pointer_length(layout.ruby.font_family_ptr,
                                     layout.ruby.font_family_len) ||
      !pine::validate_pointer_length(layout.inline_atoms.text_ptr,
                                     layout.inline_atoms.text_len) ||
      !pine::validate_pointer_length(layout.inline_atoms.font_family_ptr,
                                     layout.inline_atoms.font_family_len) ||
      !pine::validate_pointer_length(layout.accessibility.label_ptr,
                                     layout.accessibility.label_len) ||
      !pine::validate_pointer_length(layout.accessibility.action_ptr,
                                     layout.accessibility.action_len) ||
      !pine::validate_pointer_length(layout.hit_regions.action_ptr,
                                     layout.hit_regions.action_len) ||
      layout.chunk_payloads.len != layout.chunks.len) {
    return false;
  }

  handle->payload_draw_counts.reserve(layout.chunk_payloads.len);
  for (size_t index = 0; index < layout.chunk_payloads.len; ++index) {
    const PineChunkPayloadRecord &payload = layout.chunk_payloads.records[index];
    const PineChunkRecord &chunk = layout.chunks.records[index];
    if (!pine::validate_chunk_payload_spans(payload_spans(payload, layout)) ||
        payload.section_id != chunk.section_id || payload.chunk_id != chunk.chunk_id) {
      return false;
    }
    size_t draw_count = 0;
    if (!pine::checked_add_size(payload.text_run_len, &draw_count) ||
        !pine::checked_add_size(payload.image_len, &draw_count) ||
        !pine::checked_add_size(payload.ruby_len, &draw_count) ||
        !pine::checked_add_size(payload.inline_atom_len, &draw_count)) {
      return false;
    }
    handle->payload_draw_counts.push_back(draw_count);
  }
  return true;
}

bool payload_for_visible_record(const NativeLayoutHandle &handle,
                                const PineVisibleChunkRecord &visible,
                                const PineChunkPayloadRecord **payload) {
  if (payload == nullptr ||
      visible.chunk_index > static_cast<size_t>(std::numeric_limits<int32_t>::max()) ||
      !pine::validate_record_index(visible.chunk_index, handle.layout.chunks.len) ||
      !pine::validate_record_index(visible.chunk_index,
                                   handle.layout.chunk_payloads.len)) {
    return false;
  }
  const PineChunkRecord &chunk = handle.layout.chunks.records[visible.chunk_index];
  const PineChunkPayloadRecord &candidate =
      handle.layout.chunk_payloads.records[visible.chunk_index];
  if (visible.section_id != chunk.section_id || visible.chunk_id != chunk.chunk_id ||
      visible.section_id != candidate.section_id || visible.chunk_id != candidate.chunk_id) {
    return false;
  }
  *payload = &candidate;
  return true;
}

bool write_visible_records(NativeLayoutHandle *handle,
                           float viewport_x,
                           float viewport_y,
                           float viewport_width,
                           float viewport_height,
                           size_t *visible_len) {
  if (handle == nullptr || visible_len == nullptr) {
    return false;
  }
  uint32_t error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                                     handle->layout.chunks.len,
                                                     viewport_x,
                                                     viewport_y,
                                                     viewport_width,
                                                     viewport_height,
                                                     handle->visible.data(),
                                                     handle->visible.size(),
                                                     visible_len);
  if (error == PINE_FFI_ERROR_BUFFER_TOO_SMALL) {
    if (*visible_len > handle->layout.chunks.len) {
      return false;
    }
    handle->visible.assign(*visible_len, PineVisibleChunkRecord{});
    handle->visible_buffer_resize_count += 1;
#if PINE_NATIVE_PROFILE
    g_profile_visible_buffer_resize_count += 1;
#endif
    error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                               handle->layout.chunks.len,
                                               viewport_x,
                                               viewport_y,
                                               viewport_width,
                                               viewport_height,
                                               handle->visible.data(),
                                               handle->visible.size(),
                                               visible_len);
  }
  if (error != kOk || *visible_len > handle->layout.chunks.len ||
      *visible_len > handle->visible.size()) {
    return false;
  }
  for (size_t index = 0; index < *visible_len; ++index) {
    const PineChunkPayloadRecord *payload = nullptr;
    if (!payload_for_visible_record(*handle, handle->visible[index], &payload)) {
      return false;
    }
  }
  return true;
}

bool is_better_action_candidate(float area,
                                size_t aggregate_index,
                                bool has_selected,
                                float selected_area,
                                size_t selected_index) {
  if (!std::isfinite(area) || area <= 0.0F) {
    return false;
  }
  return !has_selected || area < selected_area ||
         (area == selected_area && aggregate_index < selected_index);
}

bool action_record_matches(const PineHitRegionRecord &record,
                           const DecodedAction &action) {
  const bool semantic_matches =
      (record.action_kind == PINE_ACTION_LINK && record.kind == PINE_HIT_KIND_LINK) ||
      (record.action_kind == PINE_ACTION_NOTE && record.kind == PINE_HIT_KIND_NOTE);
  return semantic_matches && record.action_id != 0 &&
         record.section_id == action.section_id &&
         record.source_start == action.source_start &&
         record.source_end == action.source_end &&
         record.action_kind == action.action_kind;
}

bool accessibility_action_record_matches(const PineAccessibilityRecord &record,
                                          const DecodedAction &action) {
  const bool semantic_matches =
      (record.action_kind == PINE_ACTION_LINK &&
       record.role == PINE_ACCESSIBILITY_ROLE_LINK) ||
      (record.action_kind == PINE_ACTION_NOTE &&
       record.role == PINE_ACCESSIBILITY_ROLE_NOTE);
  return semantic_matches && record.action_id != 0 &&
         record.section_id == action.section_id &&
         record.source_start == action.source_start &&
         record.source_end == action.source_end &&
         record.action_kind == action.action_kind;
}

bool build_decoded_layout_cache(NativeLayoutHandle *handle) {
  if (!validate_native_layout_structure(handle)) {
    return false;
  }
  const PineNativeLayout &layout = handle->layout;

  handle->text_runs.reserve(layout.text_runs.len);
  for (size_t index = 0; index < layout.text_runs.len; ++index) {
    const PineTextRunRecord &record = layout.text_runs.runs[index];
    const auto text = decode_span(layout.text_runs.text_ptr,
                                  layout.text_runs.text_len,
                                  record.text_offset,
                                  record.text_len);
    const auto font_family = decode_span(layout.text_runs.font_family_ptr,
                                         layout.text_runs.font_family_len,
                                         record.font_family_offset,
                                         record.font_family_len);
    if (!text || !font_family || !pine::fits_jni_string_length(text->size()) ||
        !pine::fits_jni_string_length(font_family->size())) {
      return false;
    }
    handle->text_runs.push_back(DecodedTextRecord{*text, *font_family});
  }

  handle->ruby.reserve(layout.ruby.len);
  for (size_t index = 0; index < layout.ruby.len; ++index) {
    const PineRubyRecord &record = layout.ruby.records[index];
    const auto text = decode_span(layout.ruby.text_ptr,
                                  layout.ruby.text_len,
                                  record.text_offset,
                                  record.text_len);
    const auto font_family = decode_span(layout.ruby.font_family_ptr,
                                         layout.ruby.font_family_len,
                                         record.font_family_offset,
                                         record.font_family_len);
    if (!text || !font_family || !pine::fits_jni_string_length(text->size()) ||
        !pine::fits_jni_string_length(font_family->size())) {
      return false;
    }
    handle->ruby.push_back(DecodedTextRecord{*text, *font_family});
  }

  handle->inline_atoms.reserve(layout.inline_atoms.len);
  for (size_t index = 0; index < layout.inline_atoms.len; ++index) {
    const PineInlineAtomRecord &record = layout.inline_atoms.records[index];
    const auto text = decode_span(layout.inline_atoms.text_ptr,
                                  layout.inline_atoms.text_len,
                                  record.text_offset,
                                  record.text_len);
    const auto font_family = decode_span(layout.inline_atoms.font_family_ptr,
                                         layout.inline_atoms.font_family_len,
                                         record.font_family_offset,
                                         record.font_family_len);
    if (!text || !font_family || !pine::fits_jni_string_length(text->size()) ||
        !pine::fits_jni_string_length(font_family->size())) {
      return false;
    }
    handle->inline_atoms.push_back(DecodedTextRecord{*text, *font_family});
  }

  handle->accessibility_labels.reserve(layout.accessibility.len);
  for (size_t index = 0; index < layout.accessibility.len; ++index) {
    const PineAccessibilityRecord &record = layout.accessibility.records[index];
    const auto label = decode_span(layout.accessibility.label_ptr,
                                   layout.accessibility.label_len,
                                   record.label_offset,
                                   record.label_len);
    const auto semantic = accessibility_semantic(record.role);
    if (!label || !semantic || !pine::fits_jni_string_length(label->size())) {
      return false;
    }
    handle->accessibility_labels.push_back(*label);
    if (!cache_action_descriptor(
            handle,
            pine::ActionDescriptor{record.action_id,
                                   record.action_kind,
                                   record.action_offset,
                                   record.action_len,
                                   layout.accessibility.action_ptr,
                                   layout.accessibility.action_len,
                                   record.section_id,
                                   record.source_start,
                                   record.source_end,
                                   *semantic})) {
      return false;
    }
  }

  for (size_t index = 0; index < layout.hit_regions.len; ++index) {
    const PineHitRegionRecord &record = layout.hit_regions.records[index];
    const auto semantic = hit_semantic(record.kind);
    if (!semantic ||
        !cache_action_descriptor(
            handle,
            pine::ActionDescriptor{record.action_id,
                                   record.action_kind,
                                   record.action_offset,
                                   record.action_len,
                                   layout.hit_regions.action_ptr,
                                   layout.hit_regions.action_len,
                                   record.section_id,
                                   record.source_start,
                                   record.source_end,
                                   *semantic})) {
      return false;
    }
  }
  return true;
}

bool draw_text_runs(JNIEnv *env,
                    jobject sink,
                    jmethodID method,
                    const NativeLayoutHandle &handle,
                    const PineChunkPayloadRecord &payload) {
  for (size_t relative = 0; relative < payload.text_run_len; ++relative) {
    const size_t index = payload.text_run_offset + relative;
    const PineTextRunRecord &record = handle.layout.text_runs.runs[index];
    const DecodedTextRecord &decoded = handle.text_runs[index];
    jstring text = nullptr;
    if (!new_java_string_checked(env, decoded.text, &text)) {
      return false;
    }
    jstring font_family = nullptr;
    if (!new_java_string_checked(env, decoded.font_family, &font_family)) {
      return false;
    }
    env->CallVoidMethod(sink,
                        method,
                        static_cast<jint>(record.section_id),
                        static_cast<jint>(record.chunk_id),
                        text,
                        font_family,
                        record.x,
                        record.y,
                        record.width,
                        record.height,
                        record.baseline,
                        record.font_size,
                        static_cast<jint>(record.font_weight),
                        record.line_height,
                        static_cast<jint>(record.color_rgba),
                        static_cast<jint>(record.writing_mode));
    if (env->ExceptionCheck()) {
      return false;
    }
    env->DeleteLocalRef(text);
    env->DeleteLocalRef(font_family);
  }
  return true;
}

bool draw_ruby(JNIEnv *env,
               jobject sink,
               jmethodID method,
               const NativeLayoutHandle &handle,
               const PineChunkPayloadRecord &payload) {
  for (size_t relative = 0; relative < payload.ruby_len; ++relative) {
    const size_t index = payload.ruby_offset + relative;
    const PineRubyRecord &record = handle.layout.ruby.records[index];
    const DecodedTextRecord &decoded = handle.ruby[index];
    jstring text = nullptr;
    if (!new_java_string_checked(env, decoded.text, &text)) {
      return false;
    }
    jstring font_family = nullptr;
    if (!new_java_string_checked(env, decoded.font_family, &font_family)) {
      return false;
    }
    env->CallVoidMethod(sink,
                        method,
                        static_cast<jint>(record.section_id),
                        static_cast<jint>(record.chunk_id),
                        text,
                        font_family,
                        record.base_x,
                        record.base_y,
                        record.base_width,
                        record.base_height,
                        record.ruby_x,
                        record.ruby_y,
                        record.ruby_width,
                        record.ruby_height,
                        record.font_size,
                        static_cast<jint>(record.font_weight),
                        record.line_height,
                        static_cast<jint>(record.color_rgba),
                        static_cast<jint>(record.writing_mode));
    if (env->ExceptionCheck()) {
      return false;
    }
    env->DeleteLocalRef(text);
    env->DeleteLocalRef(font_family);
  }
  return true;
}

bool draw_inline_atoms(JNIEnv *env,
                       jobject sink,
                       jmethodID method,
                       const NativeLayoutHandle &handle,
                       const PineChunkPayloadRecord &payload) {
  for (size_t relative = 0; relative < payload.inline_atom_len; ++relative) {
    const size_t index = payload.inline_atom_offset + relative;
    const PineInlineAtomRecord &record = handle.layout.inline_atoms.records[index];
    const DecodedTextRecord &decoded = handle.inline_atoms[index];
    jstring text = nullptr;
    if (!new_java_string_checked(env, decoded.text, &text)) {
      return false;
    }
    jstring font_family = nullptr;
    if (!new_java_string_checked(env, decoded.font_family, &font_family)) {
      return false;
    }
    env->CallVoidMethod(sink,
                        method,
                        static_cast<jint>(record.section_id),
                        static_cast<jint>(record.chunk_id),
                        static_cast<jint>(record.kind),
                        text,
                        font_family,
                        record.x,
                        record.y,
                        record.width,
                        record.height,
                        record.font_size,
                        static_cast<jint>(record.font_weight),
                        record.line_height,
                        static_cast<jint>(record.color_rgba),
                        static_cast<jint>(record.writing_mode));
    if (env->ExceptionCheck()) {
      return false;
    }
    env->DeleteLocalRef(text);
    env->DeleteLocalRef(font_family);
  }
  return true;
}

bool draw_images(JNIEnv *env,
                 jobject sink,
                 jmethodID method,
                 const PineNativeLayout &layout,
                 const PineChunkPayloadRecord &payload) {
  for (size_t relative = 0; relative < payload.image_len; ++relative) {
    const size_t index = payload.image_offset + relative;
    const PineImageRecord &record = layout.images.images[index];
    env->CallVoidMethod(sink,
                        method,
                        static_cast<jint>(record.section_id),
                        static_cast<jint>(record.chunk_id),
                        static_cast<jint>(record.asset_id),
                        record.x,
                        record.y,
                        record.width,
                        record.height,
                        record.intrinsic_width,
                        record.intrinsic_height);
    if (env->ExceptionCheck()) {
      return false;
    }
  }
  return true;
}

}  // namespace

extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_sample_PineNativeRendererSample_layoutSource(JNIEnv *env,
                                                           jobject,
                                                           jbyteArray content,
                                                           jint source_format,
                                                           jfloat viewport_width,
                                                           jfloat viewport_height,
                                                           jobject shaper_object) noexcept {
  return jni_exception_boundary<jlong>(env, 0, [&]() -> jlong {
    if (pine_ffi_abi_version() != PINE_FFI_ABI_VERSION) {
      throw_illegal_state(env, "pine_ffi ABI version mismatch");
      return 0;
    }
    if (content == nullptr) {
      throw_illegal_argument(env, "source content is null");
      return 0;
    }

    const jsize content_length = env->GetArrayLength(content);
    if (env->ExceptionCheck()) {
      return 0;
    }
    std::vector<uint8_t> bytes(static_cast<size_t>(content_length));
    if (!bytes.empty()) {
      env->GetByteArrayRegion(content,
                              0,
                              content_length,
                              reinterpret_cast<jbyte *>(bytes.data()));
      if (env->ExceptionCheck()) {
        return 0;
      }
    }
    const uint32_t format = static_cast<uint32_t>(source_format);
    if (format != PINE_SOURCE_FORMAT_PLAIN_TEXT && format != PINE_SOURCE_FORMAT_MARKDOWN &&
        format != PINE_SOURCE_FORMAT_XHTML) {
      throw_illegal_state(env, "unknown Pine source format");
      return 0;
    }

    auto handle = std::make_unique<NativeLayoutHandle>();
    handle->visible.assign(256, PineVisibleChunkRecord{});
    HostShaperContext shaper_context{
        env,
        shaper_object,
        nullptr,
        false,
    };
    if (shaper_object != nullptr) {
      jclass shaper_class = env->GetObjectClass(shaper_object);
      const bool pending_class_exception = env->ExceptionCheck();
      if (shaper_class == nullptr || pending_class_exception) {
        return 0;
      }
      shaper_context.shape_run =
          env->GetMethodID(shaper_class,
                           "shapeRun",
                           "(Ljava/lang/String;Ljava/lang/String;FIFI)[F");
      const bool pending_method_exception = env->ExceptionCheck();
      if (shaper_context.shape_run == nullptr || pending_method_exception) {
        return 0;
      }
      env->DeleteLocalRef(shaper_class);
    }
    PineHostShaper shaper{
        shaper_context.shape_run == nullptr ? fallback_shape_run : kotlin_shape_run,
        &shaper_context,
    };
    handle->layout = pine_layout_native_with_shaper(format,
                                                    bytes.data(),
                                                    bytes.size(),
                                                    viewport_width,
                                                    viewport_height,
                                                    shaper);
    handle->owns_layout = true;
    const bool pending_shaper_exception = env->ExceptionCheck();
    if (shaper_context.failed || pending_shaper_exception) {
      if (!pending_shaper_exception) {
        throw_illegal_state(env, "native host shaping callback failed");
      }
      return 0;
    }
    if (handle->layout.error_code != kOk) {
      throw_illegal_state(env, "pine_layout_native_with_shaper failed");
      return 0;
    }
    if (!build_decoded_layout_cache(handle.get())) {
      throw_illegal_state(env, "pine native layout contains invalid UTF-8 or action metadata");
      return 0;
    }
    return reinterpret_cast<jlong>(handle.release());
  });
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_abiVersion(JNIEnv *, jobject) noexcept {
  return static_cast<jint>(pine_ffi_abi_version());
}

template <typename Profile>
static inline __attribute__((always_inline)) jint draw_visible_impl(
    JNIEnv *env,
    jlong layout_handle,
    jfloat viewport_x,
    jfloat viewport_y,
    jfloat viewport_width,
    jfloat viewport_height,
    jobject sink,
    const Profile &profile) {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return 0;
  }
  if (sink == nullptr) {
    throw_illegal_state(env, "draw sink is null");
    return 0;
  }

  size_t visible_len = 0;
#if PINE_NATIVE_PROFILE
  uint64_t attempt_start_ns = 0;
  if constexpr (Profile::enabled) {
    attempt_start_ns = monotonic_now_ns();
  }
#endif
  uint32_t error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                                     handle->layout.chunks.len,
                                                     viewport_x,
                                                     viewport_y,
                                                     viewport_width,
                                                     viewport_height,
                                                     handle->visible.data(),
                                                     handle->visible.size(),
                                                     &visible_len);
#if PINE_NATIVE_PROFILE
  if constexpr (Profile::enabled) {
    const uint64_t attempt_end_ns = monotonic_now_ns();
    if (attempt_start_ns == 0 || attempt_end_ns < attempt_start_ns ||
        profile.record(attempt_start_ns, attempt_end_ns - attempt_start_ns) ==
            DrawProfileRecordResult::kTerminal) {
      if (!env->ExceptionCheck()) {
        throw_illegal_state(env, "pine profile visible lookup sink failed");
      }
      return 0;
    }
  }
#endif
  if (error == PINE_FFI_ERROR_BUFFER_TOO_SMALL) {
    if (visible_len > handle->layout.chunks.len ||
        visible_len > static_cast<size_t>(std::numeric_limits<jint>::max())) {
      throw_illegal_state(env, "visible query returned an invalid required record count");
      return 0;
    }
    handle->visible.assign(visible_len, PineVisibleChunkRecord{});
    handle->visible_buffer_resize_count += 1;
#if PINE_NATIVE_PROFILE
    g_profile_visible_buffer_resize_count += 1;
#endif
#if PINE_NATIVE_PROFILE
    if constexpr (Profile::enabled) {
      attempt_start_ns = monotonic_now_ns();
    }
#endif
    error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                             handle->layout.chunks.len,
                                             viewport_x,
                                             viewport_y,
                                             viewport_width,
                                             viewport_height,
                                             handle->visible.data(),
                                             handle->visible.size(),
                                             &visible_len);
#if PINE_NATIVE_PROFILE
    if constexpr (Profile::enabled) {
      const uint64_t attempt_end_ns = monotonic_now_ns();
      if (attempt_start_ns == 0 || attempt_end_ns < attempt_start_ns ||
          profile.record(attempt_start_ns, attempt_end_ns - attempt_start_ns) ==
              DrawProfileRecordResult::kTerminal) {
        if (!env->ExceptionCheck()) {
          throw_illegal_state(env, "pine profile visible lookup sink failed");
        }
        return 0;
      }
    }
#endif
  }
  if (error != kOk) {
    throw_illegal_state(env, "pine_visible_chunks_write_records failed");
    return 0;
  }
  if (visible_len > handle->layout.chunks.len ||
      visible_len > handle->visible.size() ||
      visible_len > static_cast<size_t>(std::numeric_limits<jint>::max())) {
    throw_illegal_state(env, "visible query returned more records than the output buffer");
    return 0;
  }
  for (size_t index = 0; index < visible_len; ++index) {
    const PineChunkPayloadRecord *payload = nullptr;
    if (!payload_for_visible_record(*handle, handle->visible[index], &payload)) {
      throw_illegal_state(env, "visible query returned an invalid chunk index or identity");
      return 0;
    }
  }

  if (visible_len > 0) {
    handle->last_visible_chunk_start_index =
        static_cast<int32_t>(handle->visible[0].chunk_index);
    handle->last_visible_chunk_end_index =
        static_cast<int32_t>(handle->visible[visible_len - 1].chunk_index);
  } else {
    handle->last_visible_chunk_start_index = -1;
    handle->last_visible_chunk_end_index = -1;
  }
  handle->last_visible_payload_slice_count = 0;
  handle->last_visible_payload_source_match_count = 0;
  handle->last_visible_payload_source_mismatch_count = 0;

  if (!ensure_sink_methods(env, handle, sink)) {
    if (!env->ExceptionCheck()) {
      throw_illegal_state(env, "draw sink methods are unavailable");
    }
    return 0;
  }
  const DrawSinkMethods &methods = handle->sink_methods;

  for (size_t index = 0; index < visible_len; ++index) {
    const PineVisibleChunkRecord &visible = handle->visible[index];
    const PineChunkPayloadRecord *payload = nullptr;
    if (!payload_for_visible_record(*handle, visible, &payload)) {
      throw_illegal_state(env, "visible query returned an invalid chunk index or identity");
      return 0;
    }
    if (!pine::checked_add_size(handle->payload_draw_counts[visible.chunk_index],
                                &handle->last_visible_payload_slice_count)) {
      throw_illegal_state(env, "visible payload count overflow");
      return 0;
    }
    if (visible.section_id == payload->section_id && visible.chunk_id == payload->chunk_id) {
      handle->last_visible_payload_source_match_count += 1;
    } else {
      handle->last_visible_payload_source_mismatch_count += 1;
    }
    if (!draw_text_runs(env, sink, methods.draw_text_run, *handle, *payload) ||
        !draw_ruby(env, sink, methods.draw_ruby, *handle, *payload) ||
        !draw_inline_atoms(env, sink, methods.draw_inline_atom, *handle, *payload) ||
        !draw_images(env, sink, methods.draw_image, handle->layout, *payload)) {
      return 0;
    }
  }
  return static_cast<jint>(visible_len);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_drawVisible(JNIEnv *env,
                                                          jobject,
                                                          jlong layout_handle,
                                                          jfloat viewport_x,
                                                          jfloat viewport_y,
                                                          jfloat viewport_width,
                                                          jfloat viewport_height,
                                                          jobject sink) noexcept {
  return jni_exception_boundary<jint>(env, 0, [&] {
    const EmptyDrawProfileSink profile;
    return draw_visible_impl(env,
                             layout_handle,
                             viewport_x,
                             viewport_y,
                             viewport_width,
                             viewport_height,
                             sink,
                             profile);
  });
}

extern "C" JNIEXPORT jboolean JNICALL
Java_dev_pine_sample_PineNativeRendererSample_actionAtNative(
    JNIEnv *env,
    jobject,
    jlong layout_handle,
    jfloat document_x,
    jfloat document_y,
    jfloat viewport_x,
    jfloat viewport_y,
    jfloat viewport_width,
    jfloat viewport_height,
    jlong source_generation_bits,
    jlong layout_generation_bits,
    jobject sink) noexcept {
  return jni_exception_boundary<jboolean>(env, JNI_FALSE, [&] {
    auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
    if (handle == nullptr || sink == nullptr) {
      return JNI_FALSE;
    }
    if (!std::isfinite(document_x) || !std::isfinite(document_y) ||
        !std::isfinite(viewport_x) || !std::isfinite(viewport_y) ||
        !std::isfinite(viewport_width) || !std::isfinite(viewport_height) ||
        viewport_width <= 0.0F || viewport_height <= 0.0F) {
      return JNI_FALSE;
    }

    size_t visible_len = 0;
    if (!write_visible_records(handle,
                               viewport_x,
                               viewport_y,
                               viewport_width,
                               viewport_height,
                               &visible_len)) {
      throw_illegal_state(env, "visible action query failed");
      return JNI_FALSE;
    }

    bool has_selected = false;
    float selected_area = 0.0F;
    size_t selected_index = 0;
    uint64_t selected_action_id = 0;
    for (size_t visible_index = 0; visible_index < visible_len; ++visible_index) {
      const PineVisibleChunkRecord &visible = handle->visible[visible_index];
      const PineChunkPayloadRecord *payload = nullptr;
      if (!payload_for_visible_record(*handle, visible, &payload)) {
        throw_illegal_state(env, "visible action query returned an invalid chunk");
        return JNI_FALSE;
      }
      for (size_t relative = 0; relative < payload->hit_region_len; ++relative) {
        const size_t aggregate_index = payload->hit_region_offset + relative;
        const PineHitRegionRecord &record = handle->layout.hit_regions.records[aggregate_index];
        if (record.action_kind == PINE_ACTION_NONE || record.width <= 0.0F ||
            record.height <= 0.0F || !std::isfinite(record.x) ||
            !std::isfinite(record.y) || !std::isfinite(record.width) ||
            !std::isfinite(record.height)) {
          continue;
        }
        const float right = record.x + record.width;
        const float bottom = record.y + record.height;
        const float area = record.width * record.height;
        if (!std::isfinite(right) || !std::isfinite(bottom) ||
            document_x < record.x || document_x >= right || document_y < record.y ||
            document_y >= bottom ||
            !is_better_action_candidate(
                area, aggregate_index, has_selected, selected_area, selected_index)) {
          continue;
        }
        const auto action = handle->actions.find(record.action_id);
        if (action == handle->actions.end() || !action_record_matches(record, action->second)) {
          continue;
        }
        has_selected = true;
        selected_area = area;
        selected_index = aggregate_index;
        selected_action_id = record.action_id;
      }
    }
    if (!has_selected) {
      return JNI_FALSE;
    }

    const auto selected = handle->actions.find(selected_action_id);
    if (selected == handle->actions.end()) {
      throw_illegal_state(env, "selected native action is unavailable");
      return JNI_FALSE;
    }
    const uint64_t document_version = handle->layout.document_version;
    const uint64_t action_id = selected_action_id;
    const uint32_t section_id = selected->second.section_id;
    const uint32_t source_start = selected->second.source_start;
    const uint32_t source_end = selected->second.source_end;
    const uint32_t action_kind = selected->second.action_kind;
    const std::u16string payload = selected->second.payload;
    const uint64_t source_generation = pine::jlong_to_uint64(source_generation_bits);
    const uint64_t layout_generation = pine::jlong_to_uint64(layout_generation_bits);

    jclass sink_class = env->GetObjectClass(sink);
    if (sink_class == nullptr || env->ExceptionCheck()) {
      return JNI_FALSE;
    }
    jmethodID record_action = env->GetMethodID(
        sink_class, "recordAction", "(JJJIIIILjava/lang/String;J)V");
    env->DeleteLocalRef(sink_class);
    if (record_action == nullptr || env->ExceptionCheck()) {
      return JNI_FALSE;
    }
    jstring payload_string = env->NewString(
        reinterpret_cast<const jchar *>(payload.data()), static_cast<jsize>(payload.size()));
    if (payload_string == nullptr || env->ExceptionCheck()) {
      return JNI_FALSE;
    }
    env->CallVoidMethod(sink,
                        record_action,
                        pine::uint64_to_jlong(source_generation),
                        pine::uint64_to_jlong(document_version),
                        pine::uint64_to_jlong(action_id),
                        static_cast<jint>(section_id),
                        static_cast<jint>(source_start),
                        static_cast<jint>(source_end),
                        static_cast<jint>(action_kind),
                        payload_string,
                        pine::uint64_to_jlong(layout_generation));
    env->DeleteLocalRef(payload_string);
    return env->ExceptionCheck() ? JNI_FALSE : JNI_TRUE;
  });
}

extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_sample_PineNativeRendererSample_debugRoundTripU64(JNIEnv *,
                                                                jobject,
                                                                jlong bits) noexcept {
  return pine::uint64_to_jlong(pine::jlong_to_uint64(bits));
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_debugSelectActionCandidate(
    JNIEnv *env,
    jobject,
    jfloatArray areas,
    jintArray action_kinds,
    jintArray compatible) noexcept {
  return jni_exception_boundary<jint>(env, -1, [&] {
    if (areas == nullptr || action_kinds == nullptr || compatible == nullptr) {
      return -1;
    }
    const jsize count = env->GetArrayLength(areas);
    if (env->ExceptionCheck() || env->GetArrayLength(action_kinds) != count ||
        env->ExceptionCheck() || env->GetArrayLength(compatible) != count ||
        env->ExceptionCheck()) {
      throw_illegal_argument(env, "candidate arrays must have equal lengths");
      return -1;
    }
    std::vector<jfloat> area_values(static_cast<size_t>(count));
    std::vector<jint> kind_values(static_cast<size_t>(count));
    std::vector<jint> compatibility_values(static_cast<size_t>(count));
    env->GetFloatArrayRegion(areas, 0, count, area_values.data());
    env->GetIntArrayRegion(action_kinds, 0, count, kind_values.data());
    env->GetIntArrayRegion(compatible, 0, count, compatibility_values.data());
    if (env->ExceptionCheck()) {
      return -1;
    }
    bool has_selected = false;
    float selected_area = 0.0F;
    size_t selected_index = 0;
    for (size_t index = 0; index < static_cast<size_t>(count); ++index) {
      if (kind_values[index] == PINE_ACTION_NONE || compatibility_values[index] == 0 ||
          !is_better_action_candidate(
              area_values[index], index, has_selected, selected_area, selected_index)) {
        continue;
      }
      has_selected = true;
      selected_area = area_values[index];
      selected_index = index;
    }
    return has_selected ? static_cast<jint>(selected_index) : -1;
  });
}

#if PINE_NATIVE_PROFILE
extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_drawVisibleProfiled(
    JNIEnv *env,
    jobject,
    jlong layout_handle,
    jfloat viewport_x,
    jfloat viewport_y,
    jfloat viewport_width,
    jfloat viewport_height,
    jobject sink,
    jlong measurement_origin_ns,
    jobject recorder) noexcept {
  return jni_exception_boundary<jint>(env, 0, [&] {
    jmethodID record_visible_lookup = nullptr;
    if (recorder != nullptr) {
      auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
      if (handle == nullptr) {
        throw_illegal_state(env, "layout handle is null");
        return 0;
      }
      std::lock_guard<std::mutex> lock(handle->profile_recorder_mutex);
      if (handle->profile_recorder_class == nullptr ||
          handle->record_visible_lookup == nullptr) {
        throw_illegal_state(env, "profile recorder was not prepared before draw");
        return 0;
      }
      const bool matches = env->IsInstanceOf(recorder, handle->profile_recorder_class);
      if (env->ExceptionCheck()) {
        return 0;
      }
      if (!matches) {
        throw_illegal_argument(env, "profile recorder class does not match prepared class");
        return 0;
      }
      record_visible_lookup = handle->record_visible_lookup;
    }
    const JniDrawProfileSink profile{
        env,
        recorder,
        record_visible_lookup,
        pine::jlong_to_uint64(measurement_origin_ns),
    };
    return draw_visible_impl(env,
                             layout_handle,
                             viewport_x,
                             viewport_y,
                             viewport_width,
                             viewport_height,
                             sink,
                             profile);
  });
}

static bool prepare_profile_recorder(JNIEnv *env,
                                     NativeLayoutHandle *handle,
                                     jobject recorder) {
  if (handle == nullptr || recorder == nullptr) {
    throw_illegal_argument(env, "profile layout handle and recorder are required");
    return false;
  }
  std::lock_guard<std::mutex> lock(handle->profile_recorder_mutex);
  if (handle->profile_recorder_class != nullptr) {
    const bool matches = env->IsInstanceOf(recorder, handle->profile_recorder_class);
    if (env->ExceptionCheck()) {
      return false;
    }
    if (!matches) {
      throw_illegal_argument(env, "profile recorder class does not match prepared class");
      return false;
    }
    return true;
  }
  jclass expected_class = env->FindClass("dev/pine/sample/PineNativeProfileRecorder");
  const bool pending_expected_class_exception = env->ExceptionCheck();
  if (expected_class == nullptr || pending_expected_class_exception) {
    return false;
  }
  const bool is_expected_class = env->IsInstanceOf(recorder, expected_class);
  if (env->ExceptionCheck()) {
    return false;
  }
  env->DeleteLocalRef(expected_class);
  if (!is_expected_class) {
    throw_illegal_argument(env, "profile recorder has the wrong class");
    return false;
  }
  jclass local_class = env->GetObjectClass(recorder);
  g_profile_recorder_lookup_count.fetch_add(1, std::memory_order_relaxed);
  const bool pending_class_exception = env->ExceptionCheck();
  if (local_class == nullptr || pending_class_exception) {
    return false;
  }
  jmethodID method = env->GetMethodID(local_class, "recordVisibleLookupOffsetCode", "(JJ)I");
  g_profile_recorder_lookup_count.fetch_add(1, std::memory_order_relaxed);
  const bool pending_method_exception = env->ExceptionCheck();
  if (method == nullptr || pending_method_exception) {
    if (!pending_method_exception) {
      env->DeleteLocalRef(local_class);
    }
    return false;
  }
  auto global_class = static_cast<jclass>(env->NewGlobalRef(local_class));
  const bool pending_global_class_exception = env->ExceptionCheck();
  if (global_class == nullptr || pending_global_class_exception) {
    return false;
  }
  env->DeleteLocalRef(local_class);
  handle->profile_recorder_class = global_class;
  handle->record_visible_lookup = method;
  return true;
}

extern "C" JNIEXPORT void JNICALL
Java_dev_pine_sample_PineNativeProfileClock_nativePrepareProfileRecorder(
    JNIEnv *env,
    jclass,
    jlong layout_handle,
    jobject recorder) noexcept {
  jni_exception_boundary<bool>(env, false, [&] {
    return prepare_profile_recorder(
        env,
        reinterpret_cast<NativeLayoutHandle *>(layout_handle),
        recorder);
  });
}

extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_sample_PineNativeProfileClock_nativeNowNs(JNIEnv *, jclass) noexcept {
  return pine::uint64_to_jlong(monotonic_now_ns());
}

extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_sample_PineNativeProfileClock_nativeVisibleBufferResizeCount(JNIEnv *,
                                                                           jclass) noexcept {
  return pine::uint64_to_jlong(g_profile_visible_buffer_resize_count);
}

extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_sample_PineNativeProfileClock_nativeProfileRecorderLookupCountForInstrumentation(
    JNIEnv *,
    jclass) noexcept {
  return pine::uint64_to_jlong(
      g_profile_recorder_lookup_count.load(std::memory_order_relaxed));
}

extern "C" JNIEXPORT void JNICALL
Java_dev_pine_sample_PineNativeProfileClock_nativeSetVisibleBufferCapacityForInstrumentation(
    JNIEnv *env,
    jclass,
    jlong layout_handle,
    jint capacity) noexcept {
  jni_exception_boundary<bool>(env, false, [&] {
    auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
    if (handle == nullptr || capacity < 0 || capacity > 8192) {
      throw_illegal_state(env, "invalid profile instrumentation visible buffer capacity");
      return false;
    }
    handle->visible.assign(static_cast<size_t>(capacity), PineVisibleChunkRecord{});
    return true;
  });
}
#endif

static jint accessibility_visible_impl(JNIEnv *env,
                                       jlong layout_handle,
                                       jfloat viewport_x,
                                       jfloat viewport_y,
                                       jfloat viewport_width,
                                       jfloat viewport_height,
                                       jobject sink) {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr || sink == nullptr) {
    throw_illegal_state(env, "accessibility layout handle or sink is null");
    return 0;
  }

  size_t visible_len = 0;
  uint32_t error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                                     handle->layout.chunks.len,
                                                     viewport_x,
                                                     viewport_y,
                                                     viewport_width,
                                                     viewport_height,
                                                     handle->visible.data(),
                                                     handle->visible.size(),
                                                     &visible_len);
  if (error == PINE_FFI_ERROR_BUFFER_TOO_SMALL) {
    if (visible_len > handle->layout.chunks.len ||
        visible_len > static_cast<size_t>(std::numeric_limits<jint>::max())) {
      throw_illegal_state(env,
                          "visible accessibility query returned an invalid required count");
      return 0;
    }
    handle->visible.assign(visible_len, PineVisibleChunkRecord{});
    handle->visible_buffer_resize_count += 1;
#if PINE_NATIVE_PROFILE
    g_profile_visible_buffer_resize_count += 1;
#endif
    error = pine_visible_chunks_write_records(handle->layout.chunks.records,
                                             handle->layout.chunks.len,
                                             viewport_x,
                                             viewport_y,
                                             viewport_width,
                                             viewport_height,
                                             handle->visible.data(),
                                             handle->visible.size(),
                                             &visible_len);
  }
  if (error != kOk) {
    throw_illegal_state(env, "visible accessibility query failed");
    return 0;
  }
  if (visible_len > handle->layout.chunks.len ||
      visible_len > handle->visible.size() ||
      visible_len > static_cast<size_t>(std::numeric_limits<jint>::max())) {
    throw_illegal_state(env, "visible accessibility query exceeded its output buffer");
    return 0;
  }
  std::vector<uint64_t> visible_action_ids;
  for (size_t visible_index = 0; visible_index < visible_len; ++visible_index) {
    const PineVisibleChunkRecord &visible = handle->visible[visible_index];
    const PineChunkPayloadRecord *payload = nullptr;
    if (!payload_for_visible_record(*handle, visible, &payload)) {
      throw_illegal_state(env, "visible accessibility query returned an invalid chunk");
      return 0;
    }
    for (size_t relative = 0; relative < payload->accessibility_len; ++relative) {
      const size_t index = payload->accessibility_offset + relative;
      jint converted_index = 0;
      if (!checked_android_accessibility_record_index(index, &converted_index)) {
        throw_illegal_state(env, "accessibility record index exceeds Android virtual id range");
        return 0;
      }
      const PineAccessibilityRecord &record = handle->layout.accessibility.records[index];
      if (record.action_kind != PINE_ACTION_NONE) {
        const auto action = handle->actions.find(record.action_id);
        if (action == handle->actions.end() ||
            !accessibility_action_record_matches(record, action->second)) {
          throw_illegal_state(env, "accessibility action cache is inconsistent");
          return 0;
        }
        if (std::find(visible_action_ids.begin(), visible_action_ids.end(), record.action_id) ==
            visible_action_ids.end()) {
          visible_action_ids.push_back(record.action_id);
        }
      }
    }
  }
  if (!ensure_accessibility_sink_methods(env, handle, sink)) {
    if (!env->ExceptionCheck()) {
      throw_illegal_state(env, "accessibility sink method is unavailable");
    }
    return 0;
  }

  for (const uint64_t action_id : visible_action_ids) {
    const DecodedAction &action = handle->actions.at(action_id);
    jstring action_payload = nullptr;
    if (!new_java_string_checked(env, action.payload, &action_payload)) {
      return 0;
    }
    env->CallVoidMethod(
        sink,
        handle->accessibility_sink_methods.record_accessibility_action,
        pine::uint64_to_jlong(handle->layout.document_version),
        pine::uint64_to_jlong(action_id),
        static_cast<jint>(action.section_id),
        static_cast<jint>(action.source_start),
        static_cast<jint>(action.source_end),
        static_cast<jint>(action.action_kind),
        action_payload);
    env->DeleteLocalRef(action_payload);
    if (env->ExceptionCheck()) {
      return 0;
    }
  }

  jint item_count = 0;
  for (size_t visible_index = 0; visible_index < visible_len; ++visible_index) {
    const PineVisibleChunkRecord &visible = handle->visible[visible_index];
    const PineChunkPayloadRecord *payload = nullptr;
    if (!payload_for_visible_record(*handle, visible, &payload)) {
      throw_illegal_state(env, "visible accessibility query returned an invalid chunk");
      return item_count;
    }
    for (size_t relative = 0; relative < payload->accessibility_len; ++relative) {
      const size_t index = payload->accessibility_offset + relative;
      jint record_index = 0;
      if (!checked_android_accessibility_record_index(index, &record_index)) {
        throw_illegal_state(env, "accessibility record index exceeds Android virtual id range");
        return item_count;
      }
      const PineAccessibilityRecord &record = handle->layout.accessibility.records[index];
      jstring label = nullptr;
      if (!new_java_string_checked(env, handle->accessibility_labels[index], &label)) {
        return 0;
      }
      env->CallVoidMethod(sink,
                          handle->accessibility_sink_methods.record_accessibility,
                          record_index,
                          static_cast<jint>(record.section_id),
                          static_cast<jint>(record.chunk_id),
                          static_cast<jint>(record.range_index),
                          static_cast<jint>(record.rect_index),
                          static_cast<jint>(record.role),
                          static_cast<jint>(record.source_start),
                          static_cast<jint>(record.source_end),
                          record.x,
                          record.y,
                          record.width,
                          record.height,
                          label,
                          pine::uint64_to_jlong(record.action_id));
      if (env->ExceptionCheck()) {
        env->DeleteLocalRef(label);
        return 0;
      }
      env->DeleteLocalRef(label);
      item_count += 1;
    }
  }
  return item_count;
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_accessibilityVisibleNative(JNIEnv *env,
                                                                         jobject,
                                                                         jlong layout_handle,
                                                                         jfloat viewport_x,
                                                                         jfloat viewport_y,
                                                                         jfloat viewport_width,
                                                                         jfloat viewport_height,
                                                                         jobject sink) noexcept {
  return jni_exception_boundary<jint>(env, 0, [&] {
    return accessibility_visible_impl(env,
                                      layout_handle,
                                      viewport_x,
                                      viewport_y,
                                      viewport_width,
                                      viewport_height,
                                      sink);
  });
}

// 原文のタグやルビの読みを含めず、再組版せずに本文と縦中横を選択する。
extern "C" JNIEXPORT void JNICALL
Java_dev_pine_sample_PineNativeRendererSample_visitSelectionRuns(
    JNIEnv *env, jobject, jlong layout_handle, jfloat left, jfloat top,
    jfloat right, jfloat bottom, jobject sink) noexcept {
  jni_exception_boundary<bool>(env, false, [&] {
    auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
    if (!handle || !sink) return false;
    auto type = env->GetObjectClass(sink);
    if (!type) return false;
    auto method = env->GetMethodID(type, "record", "(IILjava/lang/String;FFFFZ)V");
    env->DeleteLocalRef(type);
    if (!method) return false;
    const auto visit = [&](const auto *records, const auto &decoded) {
      for (size_t i = 0; i < decoded.size(); ++i) {
        const auto &r = records[i];
        // リスト記号の原文範囲は項目全体を含む。選択に混ぜると項目間の改行を読み飛ばす。
        if constexpr (std::is_same_v<std::decay_t<decltype(r)>, PineInlineAtomRecord>) {
          if (r.kind == PINE_INLINE_ATOM_LIST_MARKER) continue;
        }
        if (r.x >= right || r.y >= bottom || r.x + r.width <= left ||
            r.y + r.height <= top) continue;
        jstring text = nullptr;
        if (!new_java_string_checked(env, decoded[i].text, &text)) return false;
        env->CallVoidMethod(sink, method, static_cast<jint>(r.source_start),
                            static_cast<jint>(r.source_end), text, r.x, r.y, r.width, r.height,
                            static_cast<jboolean>(r.writing_mode == PINE_WRITING_MODE_VERTICAL_RL));
        env->DeleteLocalRef(text);
        if (env->ExceptionCheck()) return false;
      }
      return true;
    };
    return visit(handle->layout.text_runs.runs, handle->text_runs) &&
           visit(handle->layout.inline_atoms.records, handle->inline_atoms);
  });
}

// リンクの操作範囲は全行で共通なので、保存には表示行ごとの描画範囲を使う。
// 復元時は指定位置を越えない最後の描画単位の右上を返す。
extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_readingAnchor(
    JNIEnv *env, jobject, jlong layout_handle, jfloat left, jfloat top,
    jfloat right, jfloat bottom, jint offset, jfloatArray coordinates) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr || (coordinates != nullptr && env->GetArrayLength(coordinates) < 2)) {
    return -1;
  }
  const auto &layout = handle->layout;
  jint best = -1;
  jfloat point[2] = {};
  const auto visit = [&](const auto *records, size_t count) {
    for (size_t i = 0; i < count; ++i) {
      const auto &record = records[i];
      const auto start = static_cast<jint>(record.source_start);
      if (offset >= 0) {
        if (start > offset || start <= best) continue;
      } else {
        if ((best >= 0 && start >= best) || record.x >= right || record.y >= bottom ||
            record.x + record.width <= left || record.y + record.height <= top) continue;
      }
      best = start;
      point[0] = record.x + record.width;
      point[1] = record.y;
    }
  };
  visit(layout.text_runs.runs, layout.text_runs.len);
  visit(layout.inline_atoms.records, layout.inline_atoms.len);
  visit(layout.images.images, layout.images.len);
  if (best >= 0 && coordinates != nullptr) {
    env->SetFloatArrayRegion(coordinates, 0, 2, point);
  }
  return best;
}

extern "C" JNIEXPORT jfloat JNICALL
Java_dev_pine_sample_PineNativeRendererSample_leftOverflow(JNIEnv *, jobject,
                                                          jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    return 0.0F;
  }
  const auto &chunks = handle->layout.chunks;
  float overflow = 0.0F;
  for (size_t i = 0; i < chunks.len; ++i) {
    overflow = std::max(overflow, -chunks.records[i].x);
  }
  return overflow;
}

extern "C" JNIEXPORT jfloat JNICALL
Java_dev_pine_sample_PineNativeRendererSample_contentWidth(JNIEnv *, jobject,
                                                           jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr || handle->layout.chunks.len == 0) {
    return 0.0F;
  }
  const auto &chunks = handle->layout.chunks;
  float left = chunks.records[0].x;
  float right = left + chunks.records[0].width;
  for (size_t i = 1; i < chunks.len; ++i) {
    left = std::min(left, chunks.records[i].x);
    right = std::max(right, chunks.records[i].x + chunks.records[i].width);
  }
  return right - left;
}

extern "C" JNIEXPORT jfloat JNICALL
Java_dev_pine_sample_PineNativeRendererSample_contentHeight(JNIEnv *,
                                                            jobject,
                                                            jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr || handle->layout.chunks.len == 0) {
    return 0.0F;
  }
  const PineChunkRecord &last = handle->layout.chunks.records[handle->layout.chunks.len - 1];
  return last.y + last.height;
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_visibleBufferResizeCount(JNIEnv *env,
                                                                       jobject,
                                                                       jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return 0;
  }
  return static_cast<jint>(handle->visible_buffer_resize_count);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_lastVisibleChunkStartIndex(JNIEnv *env,
                                                                         jobject,
                                                                         jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return -1;
  }
  return static_cast<jint>(handle->last_visible_chunk_start_index);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_lastVisibleChunkEndIndex(JNIEnv *env,
                                                                       jobject,
                                                                       jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return -1;
  }
  return static_cast<jint>(handle->last_visible_chunk_end_index);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_lastVisiblePayloadSliceCount(JNIEnv *env,
                                                                           jobject,
                                                                           jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return 0;
  }
  return static_cast<jint>(handle->last_visible_payload_slice_count);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_lastVisiblePayloadSourceMatchCount(JNIEnv *env,
                                                                                 jobject,
                                                                                 jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return 0;
  }
  return static_cast<jint>(handle->last_visible_payload_source_match_count);
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_sample_PineNativeRendererSample_lastVisiblePayloadSourceMismatchCount(JNIEnv *env,
                                                                                    jobject,
                                                                                    jlong layout_handle) noexcept {
  auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
  if (handle == nullptr) {
    throw_illegal_state(env, "layout handle is null");
    return 0;
  }
  return static_cast<jint>(handle->last_visible_payload_source_mismatch_count);
}

extern "C" JNIEXPORT void JNICALL
Java_dev_pine_sample_PineNativeRendererSample_freeLayout(JNIEnv *env,
                                                         jobject,
                                                         jlong layout_handle) noexcept {
  jni_exception_boundary<bool>(env, false, [&] {
    auto *handle = reinterpret_cast<NativeLayoutHandle *>(layout_handle);
    if (handle == nullptr) {
      return true;
    }
    clear_sink_methods(env, &handle->sink_methods);
    clear_accessibility_sink_methods(env, &handle->accessibility_sink_methods);
#if PINE_NATIVE_PROFILE
    {
      std::lock_guard<std::mutex> lock(handle->profile_recorder_mutex);
      if (handle->profile_recorder_class != nullptr) {
        env->DeleteGlobalRef(handle->profile_recorder_class);
        handle->profile_recorder_class = nullptr;
        handle->record_visible_lookup = nullptr;
      }
    }
#endif
    delete handle;
    return true;
  });
}

// 全章を繰り返しても選択用の矩形は一章分だけ取得する。
extern "C" JNIEXPORT jfloatArray JNICALL
Java_dev_pine_sample_ReaderSelection_fragments(JNIEnv *env, jobject, jbyteArray content,
                                               jfloat width, jfloat height, jobject host) noexcept {
  return jni_exception_boundary<jfloatArray>(env, nullptr, [&]() -> jfloatArray {
    if (content == nullptr || host == nullptr || pine_ffi_abi_version() != PINE_FFI_ABI_VERSION) {
      throw_illegal_state(env, "invalid selection input or ABI version");
      return nullptr;
    }
    const jsize size = env->GetArrayLength(content);
    if (env->ExceptionCheck()) return nullptr;
    std::vector<uint8_t> bytes(size);
    if (size > 0) {
      env->GetByteArrayRegion(content, 0, size, reinterpret_cast<jbyte *>(bytes.data()));
      if (env->ExceptionCheck()) return nullptr;
    }
    jclass cls = env->GetObjectClass(host);
    if (cls == nullptr || env->ExceptionCheck()) return nullptr;
    jmethodID method = env->GetMethodID(cls, "shapeRun", "(Ljava/lang/String;Ljava/lang/String;FIFI)[F");
    env->DeleteLocalRef(cls);
    if (method == nullptr || env->ExceptionCheck()) return nullptr;
    HostShaperContext context{env, host, method, false};
    struct Selection {
      PineSelectionLayout data;
      ~Selection() { pine_selection_layout_free(data); }
    } selection{pine_layout_selection_fragments_with_shaper(
        PINE_SOURCE_FORMAT_XHTML, bytes.data(), bytes.size(), width, height, 0, UINT32_MAX,
        PineHostShaper{kotlin_shape_run, &context})};
    const auto &data = selection.data;
    if (env->ExceptionCheck()) return nullptr;
    if (context.failed || data.error_code != kOk || data.len > std::numeric_limits<jsize>::max() / 4) {
      throw_illegal_state(env, "selection layout failed");
      return nullptr;
    }
    std::vector<jfloat> rects;
    rects.reserve(data.len * 4);
    for (size_t i = 0; i < data.len; ++i) {
      const auto &r = data.fragments[i];
      rects.insert(rects.end(), {r.x, r.y, r.width, r.height});
    }
    auto result = env->NewFloatArray(static_cast<jsize>(rects.size()));
    if (result && !rects.empty()) {
      env->SetFloatArrayRegion(result, 0, static_cast<jsize>(rects.size()), rects.data());
    }
    return result;
  });
}

extern "C" JNIEXPORT jintArray JNICALL
Java_dev_pine_sample_PineVerticalTextLayout_segments(JNIEnv *env, jobject, jstring text) {
  return jni_exception_boundary<jintArray>(env, nullptr, [&]() -> jintArray {
    const jsize len = env->GetStringLength(text);
    if (len > std::numeric_limits<jsize>::max() / 5) {
      throw_illegal_argument(env, "vertical run is too long");
      return nullptr;
    }
    std::vector<jchar> units(len);
    env->GetStringRegion(text, 0, len, units.data());
    if (env->ExceptionCheck()) return nullptr;
    std::vector<PineVerticalSegment> parts(len);
    size_t count = 0;
    if (pine_vertical_segments(units.data(), units.size(), parts.data(), &count) != kOk) {
      throw_illegal_argument(env, "invalid vertical text");
      return nullptr;
    }
    std::vector<jint> pairs;
    pairs.reserve(count * 2);
    for (size_t i = 0; i < count; ++i) {
      pairs.push_back(static_cast<jint>(parts[i].end_utf16));
      pairs.push_back(static_cast<jint>(parts[i].form));
    }
    const auto size = static_cast<jsize>(pairs.size());
    auto result = env->NewIntArray(size);
    if (result) env->SetIntArrayRegion(result, 0, size, pairs.data());
    return result;
  });
}

extern "C" JNIEXPORT jfloatArray JNICALL
Java_dev_pine_sample_PineProportionalMetrics_trims(
    JNIEnv *env, jobject, jobject font, jint index, jint glyph, jstring text, jboolean vertical) {
  return jni_exception_boundary<jfloatArray>(env, nullptr, [&]() -> jfloatArray {
    const auto *file = static_cast<const uint8_t *>(env->GetDirectBufferAddress(font));
    const jlong size = env->GetDirectBufferCapacity(font);
    PineFontTables tables{};
    if (file == nullptr || size <= 0 ||
        pine_font_tables(file, static_cast<size_t>(size), static_cast<uint32_t>(index), &tables) !=
            kOk) {
      return nullptr;
    }
    bool upright = vertical == JNI_TRUE;
    if (upright) {
      const jsize len = env->GetStringLength(text);
      std::vector<jchar> units(len);
      env->GetStringRegion(text, 0, len, units.data());
      if (env->ExceptionCheck()) return nullptr;
      std::vector<PineVerticalSegment> parts(len);
      size_t count = 0;
      if (pine_vertical_segments(units.data(), units.size(), parts.data(), &count) != kOk ||
          count != 1) {
        return nullptr;
      }
      // 縦書きでも、横倒しで描く字は横組みの字形の空きを使う。
      upright = parts[0].form != PINE_VERTICAL_ROTATED;
    }
    const auto id = static_cast<uint32_t>(glyph);
    PineProportionalTrim trim{};
    if (pine_proportional_trims(tables, upright, &id, 1, &trim) != kOk) return nullptr;
    const jfloat values[] = {trim.start, trim.end};
    auto result = env->NewFloatArray(2);
    if (result) env->SetFloatArrayRegion(result, 0, 2, values);
    return result;
  });
}

extern "C" JNIEXPORT jfloatArray JNICALL
Java_dev_pine_sample_PineVerticalTextLayout_positions(
    JNIEnv *env, jobject, jfloatArray input, jfloat height, jfloat em) {
  return jni_exception_boundary<jfloatArray>(env, nullptr, [&]() -> jfloatArray {
    constexpr jsize stride = 5;
    const jsize len = env->GetArrayLength(input);
    if (len % stride != 0) {
      throw_illegal_argument(env, "invalid vertical metrics length");
      return nullptr;
    }
    std::vector<jfloat> data(len);
    env->GetFloatArrayRegion(input, 0, len, data.data());
    if (env->ExceptionCheck()) return nullptr;
    std::vector<PineVerticalMetric> metrics;
    metrics.reserve(len / stride);
    for (jsize i = 0; i < len; i += stride) {
      metrics.push_back({data[i], data[i+1], data[i+2], data[i+3], data[i+4]});
    }
    std::vector<PineVerticalPlacement> placed(metrics.size());
    if (pine_vertical_positions(metrics.data(), metrics.size(), height, em, placed.data()) != kOk) {
      throw_illegal_argument(env, "invalid vertical metrics");
      return nullptr;
    }
    data.clear();
    for (const auto &p : placed) {
      data.insert(data.end(), {p.start_y, p.end_y, p.offset_x, p.offset_y});
    }
    const auto size = static_cast<jsize>(data.size());
    auto result = env->NewFloatArray(size);
    if (result) env->SetFloatArrayRegion(result, 0, size, data.data());
    return result;
  });
}

// 組版中だけ JNIEnv と Kotlin の採寸処理を借りる。結果は配列へ写し、Rust の領域は戻る前に解放する。
// 先頭は組み方向、以降はページごとの原文の開始と終了。
extern "C" JNIEXPORT jintArray JNICALL
Java_dev_pine_PineBookIndex_layoutPages(JNIEnv *env, jobject, jbyteArray content, jint format,
                                        jfloat width, jfloat height, jobject host) noexcept {
  return jni_exception_boundary<jintArray>(env, nullptr, [&]() -> jintArray {
    if (content == nullptr || host == nullptr || pine_ffi_abi_version() != PINE_FFI_ABI_VERSION) {
      throw_illegal_state(env, "invalid page input or ABI version");
      return nullptr;
    }
    const jsize size = env->GetArrayLength(content);
    if (env->ExceptionCheck()) return nullptr;
    std::vector<uint8_t> bytes(size);
    if (size > 0) {
      env->GetByteArrayRegion(content, 0, size, reinterpret_cast<jbyte *>(bytes.data()));
      if (env->ExceptionCheck()) return nullptr;
    }
    jclass cls = env->GetObjectClass(host);
    if (cls == nullptr || env->ExceptionCheck()) return nullptr;
    jmethodID method = env->GetMethodID(cls, "shapeRun", "(Ljava/lang/String;Ljava/lang/String;FIFI)[F");
    env->DeleteLocalRef(cls);
    if (method == nullptr || env->ExceptionCheck()) return nullptr;
    HostShaperContext context{env, host, method, false};
    struct Pages {
      PinePageLayout data;
      ~Pages() { pine_page_layout_free(data); }
    } pages{pine_layout_pages_with_shaper(static_cast<uint32_t>(format), bytes.data(), bytes.size(),
                                          width, height, PineHostShaper{kotlin_shape_run, &context})};
    const auto &data = pages.data;
    if (env->ExceptionCheck()) return nullptr;
    if (context.failed || data.error_code != kOk || data.len > std::numeric_limits<jsize>::max() / 2 - 1) {
      throw_illegal_state(env, "page layout failed");
      return nullptr;
    }
    std::vector<jint> values;
    values.reserve(data.len * 2 + 1);
    values.push_back(static_cast<jint>(data.writing_mode));
    for (size_t i = 0; i < data.len; ++i) {
      values.push_back(static_cast<jint>(data.records[i].source_start));
      values.push_back(static_cast<jint>(data.records[i].source_end));
    }
    const auto count = static_cast<jsize>(values.size());
    auto result = env->NewIntArray(count);
    if (result) env->SetIntArrayRegion(result, 0, count, values.data());
    return result;
  });
}

extern "C" JNIEXPORT jlong JNICALL Java_dev_pine_PineBookIndex_create(JNIEnv *, jobject) noexcept {
  return reinterpret_cast<jlong>(pine_book_new());
}

extern "C" JNIEXPORT void JNICALL Java_dev_pine_PineBookIndex_free(JNIEnv *, jobject,
                                                                   jlong book) noexcept {
  pine_book_free(reinterpret_cast<PineBookIndex *>(book));
}

extern "C" JNIEXPORT jboolean JNICALL
Java_dev_pine_PineBookIndex_setChapter(JNIEnv *env, jobject, jlong book, jint chapter,
                                       jintArray pages) noexcept {
  return jni_exception_boundary<jboolean>(env, JNI_FALSE, [&]() -> jboolean {
    const jsize count = env->GetArrayLength(pages);
    if (chapter < 0 || count % 2 == 0) return JNI_FALSE;
    std::vector<jint> values(count);
    env->GetIntArrayRegion(pages, 0, count, values.data());
    if (env->ExceptionCheck()) return JNI_FALSE;
    std::vector<PinePageRecord> records;
    records.reserve(count / 2);
    for (jsize i = 1; i < count; i += 2) {
      records.push_back({static_cast<uint32_t>(values[i]), static_cast<uint32_t>(values[i + 1])});
    }
    const PinePageLayout layout{records.data(), records.size(), static_cast<uint32_t>(values[0]), kOk};
    return pine_book_set_chapter(reinterpret_cast<PineBookIndex *>(book), chapter, layout) == kOk;
  });
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_PineBookIndex_pageCount(JNIEnv *, jobject, jlong book) noexcept {
  size_t count = 0;
  pine_book_page_count(reinterpret_cast<const PineBookIndex *>(book), &count);
  return static_cast<jint>(count);
}

// 章番号、章内のページ、原文の開始位置、組み方向。該当するページがなければ null。
extern "C" JNIEXPORT jintArray JNICALL
Java_dev_pine_PineBookIndex_page(JNIEnv *env, jobject, jlong book, jint number) noexcept {
  PineBookPage page{};
  if (number < 0 || pine_book_page(reinterpret_cast<const PineBookIndex *>(book), number, &page) != kOk) {
    return nullptr;
  }
  const jint values[] = {static_cast<jint>(page.chapter), static_cast<jint>(page.chapter_page),
                         static_cast<jint>(page.source_start), static_cast<jint>(page.writing_mode)};
  auto result = env->NewIntArray(4);
  if (result) env->SetIntArrayRegion(result, 0, 4, values);
  return result;
}

extern "C" JNIEXPORT jint JNICALL
Java_dev_pine_PineBookIndex_pageAt(JNIEnv *, jobject, jlong book, jint chapter, jint offset) noexcept {
  size_t page = 0;
  if (chapter < 0 || offset < 0 ||
      pine_book_page_at(reinterpret_cast<const PineBookIndex *>(book), chapter,
                        static_cast<uint32_t>(offset), &page) != kOk) {
    return -1;
  }
  return static_cast<jint>(page);
}

// 画面の左、右の順。空きは -1。
extern "C" JNIEXPORT jintArray JNICALL
Java_dev_pine_PineBookIndex_spread(JNIEnv *env, jobject, jlong book, jint number,
                                   jboolean right_bound) noexcept {
  PineBookSpread spread{};
  if (number < 0 || pine_book_spread(reinterpret_cast<const PineBookIndex *>(book), number,
                                     right_bound == JNI_TRUE, &spread) != kOk) {
    return nullptr;
  }
  const jint values[] = {spread.has_left ? static_cast<jint>(spread.left) : -1,
                         spread.has_right ? static_cast<jint>(spread.right) : -1};
  auto result = env->NewIntArray(2);
  if (result) env->SetIntArrayRegion(result, 0, 2, values);
  return result;
}

namespace {
std::vector<uint8_t> copy_bytes(JNIEnv *env, jbyteArray input) {
  std::vector<uint8_t> bytes(env->GetArrayLength(input));
  if (!bytes.empty()) {
    env->GetByteArrayRegion(input, 0, static_cast<jsize>(bytes.size()),
                            reinterpret_cast<jbyte *>(bytes.data()));
  }
  return bytes;
}

void set_status(JNIEnv *env, jintArray status, uint32_t code) {
  const auto value = static_cast<jint>(code);
  env->SetIntArrayRegion(status, 0, 1, &value);
}
}  // namespace

// ポインターの上位ビットが立つ端末があり、負の値を失敗と区別できないため、結果は status で返す。
extern "C" JNIEXPORT jlong JNICALL
Java_dev_pine_PineEpubFile_open(JNIEnv *env, jobject, jbyteArray input, jboolean is_path,
                                jintArray status) noexcept {
  return jni_exception_boundary<jlong>(env, 0, [&]() -> jlong {
    const auto bytes = copy_bytes(env, input);
    if (env->ExceptionCheck()) return 0;
    PineEpub *epub = nullptr;
    const auto open = is_path == JNI_TRUE ? pine_epub_open_path : pine_epub_open_bytes;
    set_status(env, status, open(bytes.data(), bytes.size(), &epub));
    return reinterpret_cast<jlong>(epub);
  });
}

extern "C" JNIEXPORT void JNICALL Java_dev_pine_PineEpubFile_free(JNIEnv *, jobject,
                                                                  jlong epub) noexcept {
  pine_epub_free(reinterpret_cast<PineEpub *>(epub));
}

// kind は 0 が本の情報、1 が章、2 がファイル。
extern "C" JNIEXPORT jbyteArray JNICALL
Java_dev_pine_PineEpubFile_read(JNIEnv *env, jobject, jlong handle, jint kind, jbyteArray path,
                                jintArray status) noexcept {
  return jni_exception_boundary<jbyteArray>(env, nullptr, [&]() -> jbyteArray {
    const auto name = copy_bytes(env, path);
    if (env->ExceptionCheck()) return nullptr;
    const auto *epub = reinterpret_cast<const PineEpub *>(handle);
    struct Buffer {
      PineFfiBuffer data{};
      ~Buffer() { pine_ffi_buffer_free(data); }
    } buffer;
    const uint32_t code =
        kind == 0   ? pine_epub_package(epub, &buffer.data)
        : kind == 1 ? pine_epub_chapter(epub, name.data(), name.size(), &buffer.data)
                    : pine_epub_resource(epub, name.data(), name.size(), &buffer.data);
    set_status(env, status, code);
    if (code != kOk) return nullptr;
    const auto size = static_cast<jsize>(buffer.data.len);
    auto result = env->NewByteArray(size);
    if (result != nullptr && size > 0) {
      env->SetByteArrayRegion(result, 0, size, reinterpret_cast<const jbyte *>(buffer.data.ptr));
    }
    return result;
  });
}
