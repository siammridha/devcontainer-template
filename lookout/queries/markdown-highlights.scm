(atx_heading) @text.title
(setext_heading) @text.title

[
  (indented_code_block)
  (fenced_code_block)
] @text.literal

(code_fence_content) @none

(link_destination) @text.uri
(link_label) @text.reference

[
  (list_marker_plus)
  (list_marker_minus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
  (thematic_break)
] @punctuation.special

(block_quote) @text.quote

(backslash_escape) @string.escape
