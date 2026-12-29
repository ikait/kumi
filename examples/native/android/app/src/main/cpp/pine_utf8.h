#ifndef PINE_UTF8_H
#define PINE_UTF8_H

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <optional>
#include <string>

namespace pine {

inline bool validate_pointer_length(const void *pointer, size_t length) {
  return length == 0 || pointer != nullptr;
}

struct RecordSpan {
  size_t offset;
  size_t length;
  size_t total;
};

inline bool validate_record_span(const RecordSpan &span) {
  return span.offset <= span.total && span.length <= span.total - span.offset;
}

inline bool validate_record_index(size_t index, size_t total) {
  return index < total;
}

inline bool checked_add_size(size_t value, size_t *total) {
  if (total == nullptr || value > std::numeric_limits<size_t>::max() - *total) {
    return false;
  }
  *total += value;
  return true;
}

inline bool fits_jni_string_length(size_t length) {
  return length <= static_cast<size_t>(std::numeric_limits<int32_t>::max());
}

constexpr size_t kChunkPayloadFamilyCount = 7;

struct ChunkPayloadSpans {
  std::array<RecordSpan, kChunkPayloadFamilyCount> spans;

  ChunkPayloadSpans(RecordSpan text_runs,
                    RecordSpan images,
                    RecordSpan ruby,
                    RecordSpan visuals,
                    RecordSpan inline_atoms,
                    RecordSpan accessibility,
                    RecordSpan hit_regions)
      : spans{{text_runs,
               images,
               ruby,
               visuals,
               inline_atoms,
               accessibility,
               hit_regions}} {}
};

inline bool validate_chunk_payload_spans(const ChunkPayloadSpans &payload) {
  for (const RecordSpan &span : payload.spans) {
    if (!validate_record_span(span)) {
      return false;
    }
  }
  return true;
}

inline bool is_continuation(uint8_t byte) {
  return (byte & 0xC0U) == 0x80U;
}

inline std::optional<std::u16string> decode_utf8(const uint8_t *bytes, size_t length) {
  if (length != 0 && bytes == nullptr) {
    return std::nullopt;
  }

  std::u16string decoded;
  decoded.reserve(length);
  size_t offset = 0;
  while (offset < length) {
    const uint8_t first = bytes[offset];
    uint32_t scalar = 0;
    size_t sequence_length = 0;

    if (first <= 0x7FU) {
      scalar = first;
      sequence_length = 1;
    } else if (first >= 0xC2U && first <= 0xDFU) {
      sequence_length = 2;
      if (sequence_length > length - offset || !is_continuation(bytes[offset + 1])) {
        return std::nullopt;
      }
      scalar = (static_cast<uint32_t>(first & 0x1FU) << 6U) |
               static_cast<uint32_t>(bytes[offset + 1] & 0x3FU);
    } else if (first >= 0xE0U && first <= 0xEFU) {
      sequence_length = 3;
      if (sequence_length > length - offset || !is_continuation(bytes[offset + 1]) ||
          !is_continuation(bytes[offset + 2])) {
        return std::nullopt;
      }
      const uint8_t second = bytes[offset + 1];
      if ((first == 0xE0U && second < 0xA0U) ||
          (first == 0xEDU && second > 0x9FU)) {
        return std::nullopt;
      }
      scalar = (static_cast<uint32_t>(first & 0x0FU) << 12U) |
               (static_cast<uint32_t>(second & 0x3FU) << 6U) |
               static_cast<uint32_t>(bytes[offset + 2] & 0x3FU);
    } else if (first >= 0xF0U && first <= 0xF4U) {
      sequence_length = 4;
      if (sequence_length > length - offset || !is_continuation(bytes[offset + 1]) ||
          !is_continuation(bytes[offset + 2]) || !is_continuation(bytes[offset + 3])) {
        return std::nullopt;
      }
      const uint8_t second = bytes[offset + 1];
      if ((first == 0xF0U && second < 0x90U) ||
          (first == 0xF4U && second > 0x8FU)) {
        return std::nullopt;
      }
      scalar = (static_cast<uint32_t>(first & 0x07U) << 18U) |
               (static_cast<uint32_t>(second & 0x3FU) << 12U) |
               (static_cast<uint32_t>(bytes[offset + 2] & 0x3FU) << 6U) |
               static_cast<uint32_t>(bytes[offset + 3] & 0x3FU);
    } else {
      return std::nullopt;
    }

    if (scalar >= 0xD800U && scalar <= 0xDFFFU) {
      return std::nullopt;
    }
    if (scalar <= 0xFFFFU) {
      decoded.push_back(static_cast<char16_t>(scalar));
    } else if (scalar <= 0x10FFFFU) {
      const uint32_t supplementary = scalar - 0x10000U;
      decoded.push_back(static_cast<char16_t>(0xD800U + (supplementary >> 10U)));
      decoded.push_back(static_cast<char16_t>(0xDC00U + (supplementary & 0x3FFU)));
    } else {
      return std::nullopt;
    }
    offset += sequence_length;
  }
  return decoded;
}

enum class ActionSemantic : uint8_t {
  kText,
  kImage,
  kLink,
  kNote,
};

struct ActionDescriptor {
  uint64_t action_id;
  uint32_t action_kind;
  size_t action_offset;
  size_t action_length;
  const uint8_t *action_buffer;
  size_t action_buffer_length;
  uint32_t section_id;
  uint32_t source_start;
  uint32_t source_end;
  ActionSemantic semantic;
};

inline bool action_payload_equal(const ActionDescriptor &left,
                                 const ActionDescriptor &right) {
  if (left.action_length != right.action_length) {
    return false;
  }
  if (left.action_length == 0) {
    return true;
  }
  return std::memcmp(left.action_buffer + left.action_offset,
                     right.action_buffer + right.action_offset,
                     left.action_length) == 0;
}

inline bool validate_action_descriptor(const ActionDescriptor &descriptor,
                                       const ActionDescriptor *matching_action = nullptr) {
  if (descriptor.action_offset > descriptor.action_buffer_length ||
      descriptor.action_length > descriptor.action_buffer_length - descriptor.action_offset ||
      descriptor.source_start > descriptor.source_end) {
    return false;
  }

  if (descriptor.action_kind == 0) {
    if (descriptor.action_id != 0 || descriptor.action_offset != 0 ||
        descriptor.action_length != 0 ||
        (descriptor.semantic != ActionSemantic::kText &&
         descriptor.semantic != ActionSemantic::kImage)) {
      return false;
    }
  } else {
    const bool is_link = descriptor.action_kind == 1;
    const bool is_note = descriptor.action_kind == 2;
    if ((!is_link && !is_note) || descriptor.action_id == 0 ||
        descriptor.action_length == 0 || descriptor.action_buffer == nullptr ||
        (is_link && descriptor.semantic != ActionSemantic::kLink) ||
        (is_note && descriptor.semantic != ActionSemantic::kNote)) {
      return false;
    }
  }

  if (matching_action == nullptr) {
    return true;
  }
  if (!validate_action_descriptor(*matching_action, nullptr)) {
    return false;
  }
  return descriptor.action_id == matching_action->action_id &&
         descriptor.action_kind == matching_action->action_kind &&
         descriptor.section_id == matching_action->section_id &&
         descriptor.source_start == matching_action->source_start &&
         descriptor.source_end == matching_action->source_end &&
         action_payload_equal(descriptor, *matching_action);
}

inline int64_t uint64_to_jlong_bits(uint64_t value) {
  static_assert(sizeof(uint64_t) == sizeof(int64_t));
  int64_t converted = 0;
  std::memcpy(&converted, &value, sizeof(converted));
  return converted;
}

inline uint64_t jlong_bits_to_uint64(int64_t value) {
  static_assert(sizeof(uint64_t) == sizeof(int64_t));
  uint64_t converted = 0;
  std::memcpy(&converted, &value, sizeof(converted));
  return converted;
}

#if defined(JNI_VERSION_1_1)
inline jlong uint64_to_jlong(uint64_t value) {
  static_assert(sizeof(jlong) == sizeof(uint64_t));
  jlong converted = 0;
  std::memcpy(&converted, &value, sizeof(converted));
  return converted;
}

inline uint64_t jlong_to_uint64(jlong value) {
  static_assert(sizeof(jlong) == sizeof(uint64_t));
  uint64_t converted = 0;
  std::memcpy(&converted, &value, sizeof(converted));
  return converted;
}

inline jstring new_java_string(JNIEnv *env, const std::u16string &value) {
  static_assert(sizeof(char16_t) == sizeof(jchar));
  static_assert(std::numeric_limits<jsize>::max() == std::numeric_limits<int32_t>::max());
  if (!fits_jni_string_length(value.size())) {
    return nullptr;
  }
  const jchar empty = 0;
  const jchar *characters = value.empty()
                                ? &empty
                                : reinterpret_cast<const jchar *>(value.data());
  return env->NewString(characters,
                        static_cast<jsize>(value.size()));
}
#endif

}  // namespace pine

#endif
