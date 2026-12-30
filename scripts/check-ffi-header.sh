#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HEADER="${ROOT_DIR}/crates/pine-ffi/include/pine_ffi.h"
TMP_DIR="$(mktemp -d)"

cleanup() {
  rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

cat >"${TMP_DIR}/pine_ffi_smoke.c" <<'C_EOF'
#include "pine_ffi.h"

static void smoke_c(void) {
  PineHostShaper shaper = {0};
  PineNativeLayout layout = {0};
  PineChunkPayloadRecord payload = {0};
  PineChunkRecord chunk = {0};
  PineLayoutTaskRecord task = {0};
  PineVisibleChunkRecord visible = {0};
  PineTextRunRecord text = {0};
  PineTextRunLayout text_layout = {0};
  PineRubyRecord ruby = {0};
  PineRubyLayout ruby_layout = {0};
  PineInlineAtomRecord atom = {0};
  PineInlineAtomLayout atom_layout = {0};
  uint16_t mark = 0x3002;
  PineVerticalSegment segment;
  PineVerticalMetric metric = {16.0f, 4.0f, -4.0f, 3.0f, 3.0f};
  PineVerticalPlacement placement;
  size_t count = 0;
  (void)pine_vertical_segments(&mark, 1, &segment, &count);
  (void)pine_vertical_positions(&metric, 1, 16.0f, 16.0f, &placement);
  uint32_t glyph = 1;
  PineFontTables tables;
  PineProportionalTrim trim;
  (void)pine_font_tables(0, 0, 0, &tables);
  (void)pine_proportional_trims(tables, true, &glyph, 1, &trim);
  size_t page = 0;
  PineBookPage page_info;
  PineBookSpread spread;
  PinePageLayout pages = pine_layout_pages_with_shaper(PINE_SOURCE_FORMAT_XHTML, 0, 0, 320.0f, 640.0f, shaper);
  PineBookIndex *book = pine_book_new();
  (void)pine_book_set_chapter(book, 0, pages);
  pine_page_layout_free(pages);
  (void)pine_book_page_count(book, &page);
  (void)pine_book_page(book, 0, &page_info);
  (void)pine_book_page_at(book, 0, 0, &page);
  (void)pine_book_spread(book, 0, true, &spread);
  pine_book_free(book);
  PineEpub *epub = 0;
  PineFfiBuffer buffer = {0, 0};
  const uint8_t path[] = {'a'};
  (void)pine_epub_open_path(path, 1, &epub);
  (void)pine_epub_open_bytes(path, 1, &epub);
  (void)pine_epub_package(epub, &buffer);
  (void)pine_epub_chapter(epub, path, 1, &buffer);
  (void)pine_epub_resource(epub, path, 1, &buffer);
  pine_ffi_buffer_free(buffer);
  pine_epub_free(epub);
  size_t visible_len = 0;
  size_t task_len = 0;

  layout.error_code = PINE_FFI_ABI_VERSION;
  layout.document_version = 1;
  payload.section_id = 1;
  chunk.section_id = 1;
  payload.text_run_len = 1;
  text.writing_mode = PINE_WRITING_MODE_HORIZONTAL_TB;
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
  (void)pine_visible_chunks_write_records(&chunk, 1, 0.0f, 0.0f, 320.0f, 640.0f, &visible, 1, &visible_len);
  (void)pine_schedule_chunks_write_records(&chunk, 1, 1, 0, 1, PINE_SCROLL_DIRECTION_FORWARD, &task, 1, &task_len);
}
C_EOF

cat >"${TMP_DIR}/pine_ffi_smoke.cpp" <<'CPP_EOF'
#include "pine_ffi.h"

static void smoke_cpp() {
  PineHostShaper shaper = {};
  PineChunkRecord chunk = {};
  PineLayoutTaskRecord task = {};
  PineVisibleChunkRecord visible = {};
  PineTextRunRecord text = {};
  PineTextRunLayout text_layout = {};
  PineRubyRecord ruby = {};
  PineRubyLayout ruby_layout = {};
  PineInlineAtomRecord atom = {};
  PineInlineAtomLayout atom_layout = {};
  uint16_t mark = 0x3002;
  PineVerticalSegment segment;
  PineVerticalMetric metric = {16.0f, 4.0f, -4.0f, 3.0f, 3.0f};
  PineVerticalPlacement placement;
  size_t count = 0;
  (void)pine_vertical_segments(&mark, 1, &segment, &count);
  (void)pine_vertical_positions(&metric, 1, 16.0f, 16.0f, &placement);
  uint32_t glyph = 1;
  PineFontTables tables;
  PineProportionalTrim trim;
  (void)pine_font_tables(0, 0, 0, &tables);
  (void)pine_proportional_trims(tables, true, &glyph, 1, &trim);
  size_t page = 0;
  PineBookPage page_info;
  PineBookSpread spread;
  PinePageLayout pages = pine_layout_pages_with_shaper(PINE_SOURCE_FORMAT_XHTML, 0, 0, 320.0f, 640.0f, shaper);
  PineBookIndex *book = pine_book_new();
  (void)pine_book_set_chapter(book, 0, pages);
  pine_page_layout_free(pages);
  (void)pine_book_page_count(book, &page);
  (void)pine_book_page(book, 0, &page_info);
  (void)pine_book_page_at(book, 0, 0, &page);
  (void)pine_book_spread(book, 0, true, &spread);
  pine_book_free(book);
  PineEpub *epub = 0;
  PineFfiBuffer buffer = {0, 0};
  const uint8_t path[] = {'a'};
  (void)pine_epub_open_path(path, 1, &epub);
  (void)pine_epub_open_bytes(path, 1, &epub);
  (void)pine_epub_package(epub, &buffer);
  (void)pine_epub_chapter(epub, path, 1, &buffer);
  (void)pine_epub_resource(epub, path, 1, &buffer);
  pine_ffi_buffer_free(buffer);
  pine_epub_free(epub);
  size_t visible_len = 0;
  size_t task_len = 0;

  shaper.shape_run = nullptr;
  chunk.section_id = 1;
  task.priority = PINE_SCROLL_DIRECTION_FORWARD;
  task.order = PINE_FFI_ABI_VERSION;
  visible.chunk_index = 0;
  visible.chunk_id = PINE_FFI_ERROR_BUFFER_TOO_SMALL;
  text.font_weight = 400;
  text.text_len = 0;
  text.font_family_len = 0;
  text_layout.text_ptr = nullptr;
  text_layout.font_family_ptr = nullptr;
  ruby.font_family_len = 0;
  ruby_layout.font_family_ptr = nullptr;
  atom.font_family_len = 0;
  atom_layout.font_family_ptr = nullptr;
  (void)pine_visible_chunks_write_records(&chunk, 1, 0.0f, 0.0f, 320.0f, 640.0f, &visible, 1, &visible_len);
  (void)pine_schedule_chunks_write_records(&chunk, 1, 1, 0, 1, PINE_SCROLL_DIRECTION_FORWARD, &task, 1, &task_len);
}
CPP_EOF

"${CC:-cc}" -std=c11 -I"$(dirname "${HEADER}")" -fsyntax-only "${TMP_DIR}/pine_ffi_smoke.c"
"${CXX:-c++}" -std=c++17 -I"$(dirname "${HEADER}")" -fsyntax-only "${TMP_DIR}/pine_ffi_smoke.cpp"
