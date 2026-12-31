#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HEADER="${ROOT_DIR}/crates/kumi-ffi/include/kumi_ffi.h"
TMP_DIR="$(mktemp -d)"

cleanup() {
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

cat >"${TMP_DIR}/kumi_ffi_smoke.c" <<'C_EOF'
#include "kumi_ffi.h"

static void smoke_c(void) {
  KumiHostShaper shaper = {0};
  KumiNativeLayout layout = {0};
  KumiChunkPayloadRecord payload = {0};
  KumiChunkRecord chunk = {0};
  KumiLayoutTaskRecord task = {0};
  KumiVisibleChunkRecord visible = {0};
  KumiTextRunRecord text = {0};
  KumiTextRunLayout text_layout = {0};
  KumiRubyRecord ruby = {0};
  KumiRubyLayout ruby_layout = {0};
  KumiInlineAtomRecord atom = {0};
  KumiInlineAtomLayout atom_layout = {0};
  uint16_t mark = 0x3002;
  KumiVerticalSegment segment;
  KumiVerticalMetric metric = {16.0f, 4.0f, -4.0f, 3.0f, 3.0f};
  KumiVerticalPlacement placement;
  size_t count = 0;
  (void)kumi_vertical_segments(&mark, 1, &segment, &count);
  (void)kumi_vertical_positions(&metric, 1, 16.0f, 16.0f, &placement);
  uint32_t glyph = 1;
  KumiFontTables tables;
  KumiProportionalTrim trim;
  (void)kumi_font_tables(0, 0, 0, &tables);
  (void)kumi_proportional_trims(tables, true, &glyph, 1, &trim);
  size_t page = 0;
  KumiBookPage page_info;
  KumiBookSpread spread;
  KumiPageLayout pages = kumi_layout_pages_with_shaper(KUMI_SOURCE_FORMAT_XHTML, 0, 0, 320.0f, 640.0f, shaper);
  KumiBookIndex *book = kumi_book_new();
  (void)kumi_book_set_chapter(book, 0, pages);
  kumi_page_layout_free(pages);
  (void)kumi_book_page_count(book, &page);
  (void)kumi_book_page(book, 0, &page_info);
  (void)kumi_book_page_at(book, 0, 0, &page);
  (void)kumi_book_spread(book, 0, true, &spread);
  kumi_book_free(book);
  KumiEpub *epub = 0;
  KumiFfiBuffer buffer = {0, 0};
  const uint8_t path[] = {'a'};
  (void)kumi_epub_open_path(path, 1, &epub);
  (void)kumi_epub_open_bytes(path, 1, &epub);
  (void)kumi_epub_package(epub, &buffer);
  (void)kumi_epub_chapter(epub, path, 1, &buffer);
  (void)kumi_epub_resource(epub, path, 1, &buffer);
  kumi_ffi_buffer_free(buffer);
  kumi_epub_free(epub);
  size_t visible_len = 0;
  size_t task_len = 0;

  layout.error_code = KUMI_FFI_ABI_VERSION;
  layout.document_version = 1;
  payload.section_id = 1;
  chunk.section_id = 1;
  payload.text_run_len = 1;
  text.writing_mode = KUMI_WRITING_MODE_HORIZONTAL_TB;
  text.font_weight = 400;
  text.text_offset = 0;
  text.font_family_offset = 0;
  text_layout.text_ptr = 0;
  text_layout.text_len = 0;
  text_layout.font_family_ptr = 0;
  text_layout.font_family_len = 0;
  ruby.font_weight = 400;
  ruby.font_family_offset = 0;
  ruby_layout.font_family_ptr = 0;
  ruby_layout.font_family_len = 0;
  atom.font_weight = 400;
  atom.font_family_offset = 0;
  atom_layout.font_family_ptr = 0;
  atom_layout.font_family_len = 0;
  visible.chunk_index = 0;
  (void)kumi_visible_chunks_write_records(&chunk, 1, 0.0f, 0.0f, 320.0f, 640.0f, &visible, 1, &visible_len);
  (void)kumi_schedule_chunks_write_records(&chunk, 1, 1, 0, 1, KUMI_SCROLL_DIRECTION_FORWARD, &task, 1, &task_len);
}
C_EOF

cat >"${TMP_DIR}/kumi_ffi_smoke.cpp" <<'CPP_EOF'
#include "kumi_ffi.h"

static void smoke_cpp() {
  KumiHostShaper shaper = {};
  KumiChunkRecord chunk = {};
  KumiLayoutTaskRecord task = {};
  KumiVisibleChunkRecord visible = {};
  KumiTextRunRecord text = {};
  KumiTextRunLayout text_layout = {};
  KumiRubyRecord ruby = {};
  KumiRubyLayout ruby_layout = {};
  KumiInlineAtomRecord atom = {};
  KumiInlineAtomLayout atom_layout = {};
  uint16_t mark = 0x3002;
  KumiVerticalSegment segment;
  KumiVerticalMetric metric = {16.0f, 4.0f, -4.0f, 3.0f, 3.0f};
  KumiVerticalPlacement placement;
  size_t count = 0;
  (void)kumi_vertical_segments(&mark, 1, &segment, &count);
  (void)kumi_vertical_positions(&metric, 1, 16.0f, 16.0f, &placement);
  uint32_t glyph = 1;
  KumiFontTables tables;
  KumiProportionalTrim trim;
  (void)kumi_font_tables(0, 0, 0, &tables);
  (void)kumi_proportional_trims(tables, true, &glyph, 1, &trim);
  size_t page = 0;
  KumiBookPage page_info;
  KumiBookSpread spread;
  KumiPageLayout pages = kumi_layout_pages_with_shaper(KUMI_SOURCE_FORMAT_XHTML, 0, 0, 320.0f, 640.0f, shaper);
  KumiBookIndex *book = kumi_book_new();
  (void)kumi_book_set_chapter(book, 0, pages);
  kumi_page_layout_free(pages);
  (void)kumi_book_page_count(book, &page);
  (void)kumi_book_page(book, 0, &page_info);
  (void)kumi_book_page_at(book, 0, 0, &page);
  (void)kumi_book_spread(book, 0, true, &spread);
  kumi_book_free(book);
  KumiEpub *epub = 0;
  KumiFfiBuffer buffer = {0, 0};
  const uint8_t path[] = {'a'};
  (void)kumi_epub_open_path(path, 1, &epub);
  (void)kumi_epub_open_bytes(path, 1, &epub);
  (void)kumi_epub_package(epub, &buffer);
  (void)kumi_epub_chapter(epub, path, 1, &buffer);
  (void)kumi_epub_resource(epub, path, 1, &buffer);
  kumi_ffi_buffer_free(buffer);
  kumi_epub_free(epub);
  size_t visible_len = 0;
  size_t task_len = 0;

  shaper.shape_run = nullptr;
  chunk.section_id = 1;
  task.priority = KUMI_SCROLL_DIRECTION_FORWARD;
  task.order = KUMI_FFI_ABI_VERSION;
  visible.chunk_index = 0;
  visible.chunk_id = KUMI_FFI_ERROR_BUFFER_TOO_SMALL;
  text.font_weight = 400;
  text.text_len = 0;
  text.font_family_len = 0;
  text_layout.text_ptr = nullptr;
  text_layout.font_family_ptr = nullptr;
  ruby.font_family_len = 0;
  ruby_layout.font_family_ptr = nullptr;
  atom.font_family_len = 0;
  atom_layout.font_family_ptr = nullptr;
  (void)kumi_visible_chunks_write_records(&chunk, 1, 0.0f, 0.0f, 320.0f, 640.0f, &visible, 1, &visible_len);
  (void)kumi_schedule_chunks_write_records(&chunk, 1, 1, 0, 1, KUMI_SCROLL_DIRECTION_FORWARD, &task, 1, &task_len);
}
CPP_EOF

"${CC:-cc}" -std=c11 -I"$(dirname "${HEADER}")" -fsyntax-only "${TMP_DIR}/kumi_ffi_smoke.c"
"${CXX:-c++}" -std=c++17 -I"$(dirname "${HEADER}")" -fsyntax-only "${TMP_DIR}/kumi_ffi_smoke.cpp"
