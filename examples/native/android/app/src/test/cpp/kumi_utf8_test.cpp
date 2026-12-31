#include "../../main/cpp/kumi_utf8.h"

#include <cstdint>
#include <iostream>
#include <limits>
#include <string>
#include <vector>

#define REQUIRE(expression)                                                        \
  do {                                                                             \
    if (!(expression)) {                                                           \
      std::cerr << "requirement failed at line " << __LINE__ << ": " #expression \
                << '\n';                                                          \
      return 1;                                                                    \
    }                                                                              \
  } while (false)

namespace {

std::optional<std::u16string> decode(const std::vector<uint8_t> &bytes) {
  return kumi::decode_utf8(bytes.data(), bytes.size());
}

kumi::ActionDescriptor descriptor(uint64_t id,
                                  uint32_t kind,
                                  size_t offset,
                                  size_t length,
                                  const std::vector<uint8_t> &buffer,
                                  kumi::ActionSemantic semantic,
                                  uint32_t section_id = 1,
                                  uint32_t source_start = 2,
                                  uint32_t source_end = 6) {
  return kumi::ActionDescriptor{id,
                                kind,
                                offset,
                                length,
                                buffer.data(),
                                buffer.size(),
                                section_id,
                                source_start,
                                source_end,
                                semantic};
}

}  // namespace

int main() {
  REQUIRE(decode({'A', 'S', 'C', 'I', 'I'}) == u"ASCII");
  REQUIRE(decode({0xE6, 0x9C, 0xAC, 0xE6, 0x96, 0x87}) == u"本文");
  REQUIRE(decode({0xF0, 0x9F, 0x98, 0x80}) == std::u16string({0xD83D, 0xDE00}));
  REQUIRE(decode({'a', 0x00, 'b'}) == std::u16string({u'a', u'\0', u'b'}));

  REQUIRE(!decode({0xC0, 0xAF}));
  REQUIRE(!decode({0x80}));
  REQUIRE(!decode({0xF0, 0x9F, 0x98}));
  REQUIRE(!decode({0xED, 0xA0, 0x80}));
  REQUIRE(!decode({0xF4, 0x90, 0x80, 0x80}));

  for (uint64_t value : {uint64_t{1} << 63, std::numeric_limits<uint64_t>::max()}) {
    REQUIRE(kumi::jlong_bits_to_uint64(kumi::uint64_to_jlong_bits(value)) == value);
  }

  REQUIRE(kumi::fits_jni_string_length(0));
  REQUIRE(kumi::fits_jni_string_length(
      static_cast<size_t>(std::numeric_limits<int32_t>::max())));
  REQUIRE(!kumi::fits_jni_string_length(
      static_cast<size_t>(std::numeric_limits<int32_t>::max()) + 1U));

  const std::vector<uint8_t> link{'l', 'i', 'n', 'k'};
  const std::vector<uint8_t> note{'n', 'o', 't', 'e'};
  const std::vector<uint8_t> empty;
  const std::vector<kumi::ActionSemantic> semantics{
      kumi::ActionSemantic::kText,
      kumi::ActionSemantic::kImage,
      kumi::ActionSemantic::kLink,
      kumi::ActionSemantic::kNote,
  };
  for (uint32_t kind : {0U, 1U, 2U}) {
    for (kumi::ActionSemantic semantic : semantics) {
      const bool interactive = kind != 0;
      const std::vector<uint8_t> &buffer = kind == 2 ? note : link;
      const auto candidate = descriptor(interactive ? kind : 0,
                                        kind,
                                        0,
                                        interactive ? buffer.size() : 0,
                                        interactive ? buffer : empty,
                                        semantic);
      const bool expected =
          (kind == 0 && (semantic == kumi::ActionSemantic::kText ||
                         semantic == kumi::ActionSemantic::kImage)) ||
          (kind == 1 && semantic == kumi::ActionSemantic::kLink) ||
          (kind == 2 && semantic == kumi::ActionSemantic::kNote);
      REQUIRE(kumi::validate_action_descriptor(candidate) == expected);
    }
  }

  const auto valid_link = descriptor(1, 1, 0, link.size(), link,
                                     kumi::ActionSemantic::kLink);

  REQUIRE(!kumi::validate_action_descriptor(
      descriptor(1, 99, 0, link.size(), link, kumi::ActionSemantic::kLink)));
  REQUIRE(!kumi::validate_action_descriptor(
      descriptor(0, 1, 0, link.size(), link, kumi::ActionSemantic::kLink)));
  REQUIRE(!kumi::validate_action_descriptor(
      descriptor(1, 1, std::numeric_limits<size_t>::max(), 2, link,
                 kumi::ActionSemantic::kLink)));
  REQUIRE(!kumi::validate_action_descriptor(
      descriptor(1, 1, 0, link.size(), link, kumi::ActionSemantic::kNote)));
  REQUIRE(!kumi::validate_action_descriptor(
      descriptor(1, 1, 0, 0, empty, kumi::ActionSemantic::kLink)));

  const auto wrong_section = descriptor(1, 1, 0, link.size(), link,
                                        kumi::ActionSemantic::kLink, 2);
  const std::vector<uint8_t> other{'o', 't', 'h', 'e', 'r'};
  const auto wrong_payload = descriptor(1, 1, 0, other.size(), other,
                                        kumi::ActionSemantic::kLink);
  REQUIRE(!kumi::validate_action_descriptor(wrong_section, &valid_link));
  REQUIRE(!kumi::validate_action_descriptor(wrong_payload, &valid_link));

  int record = 0;
  REQUIRE(kumi::validate_pointer_length(nullptr, 0));
  REQUIRE(!kumi::validate_pointer_length(nullptr, 1));
  REQUIRE(kumi::validate_pointer_length(&record, 1));
  REQUIRE(kumi::validate_record_span(kumi::RecordSpan{0, 0, 0}));
  REQUIRE(kumi::validate_record_span(kumi::RecordSpan{2, 3, 5}));
  REQUIRE(!kumi::validate_record_span(
      kumi::RecordSpan{std::numeric_limits<size_t>::max(), 1, 5}));
  REQUIRE(!kumi::validate_record_span(kumi::RecordSpan{4, 2, 5}));

  kumi::ChunkPayloadSpans payload_spans{
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
      kumi::RecordSpan{0, 1, 1},
  };
  REQUIRE(kumi::validate_chunk_payload_spans(payload_spans));
  for (size_t family = 0; family < kumi::kChunkPayloadFamilyCount; ++family) {
    auto malformed = payload_spans;
    malformed.spans[family] =
        kumi::RecordSpan{std::numeric_limits<size_t>::max(), 1, 1};
    REQUIRE(!kumi::validate_chunk_payload_spans(malformed));
  }

  return 0;
}
