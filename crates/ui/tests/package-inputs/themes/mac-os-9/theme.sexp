(record
  (schema_version 2)
  (name "Mac OS 9")
  (fonts (some (record
      (texture_width 512)
      (texture_height 256)
      (body (record
        (path "../../assets/BOLD.ttf")
        (size 12)))
      (small (record
        (path "../../assets/BOLD.ttf")
        (size 10)))
      (title (record
        (path "../../assets/BOLD.ttf")
        (size 12)))
      (heading (record
        (path "../../assets/BOLD.ttf")
        (size 18)))
      (mono (record
        (path "../../assets/CONSOLE.ttf")
        (size 13))))))
  (icons (some (record
      (close (record
        (path "icon-close.png")))
      (expand (record
        (path "icon-expand.png")))
      (collapse (record
        (path "icon-collapse.png")))
      (check (record
        (path "icon-check.png")))
      (expand_down (record
        (path "icon-expand-down.png")))
      (open_folder (record
        (path "icon-open-folder.png")))
      (closed_folder (record
        (path "icon-closed-folder.png")))
      (file (record
        (path "icon-file.png"))))))
  (skin (record
    (metrics (record
      (default_cell_width 96)
      (padding 4)
      (window_content_insets (record
        (left 4)
        (top 4)
        (right 4)
        (bottom 4)))
      (window_scroll_layout "integrated")
      (spacing 4)
      (indent 16)
      (title_height 20)
      (window_border (record
        (left 6)
        (top 2)
        (right 5)
        (bottom 5)))
      (scrollbar_size 16)
      (scrollbar_mode "trailing_buttons_proportional")
      (thumb_size 16)
      (combo_indicator_width 20)
      (combo_padding (record
        (left 4)
        (top 2)
        (right 4)
        (bottom 2)))
      (combo_row_padding (record
        (left 4)
        (top 2)
        (right 4)
        (bottom 2)))
      (resize_grip_frame_overlap 4)))
    (fallback_frame_insets (record
      (left 2)
      (top 2)
      (right 2)
      (bottom 2)))
    (palette (record
      (text (0 0 0 255))
      (border (0 0 0 255))
      (window_background (213 214 213 255))
      (title_background (213 214 213 255))
      (title_foreground (0 0 0 255))
      (panel_background (255 255 255 255))
      (button (213 214 213 255))
      (button_hovered (213 214 213 255))
      (input (255 255 255 255))
      (input_hovered (255 255 255 255))
      (scrollbar_track (170 170 170 255))
      (scrollbar_thumb (153 153 255 255))
      (control_focus (0 0 0 255))
      (selection_background (0 0 0 255))
      (selection_foreground (255 255 255 255))
      (window_active (213 214 213 255))
      (menu_foreground (0 0 0 255))
      (menu_background (213 214 213 255))
      (disabled_background (227 228 228 255))
      (disabled_foreground (104 104 104 255))
      (disabled_title_foreground (104 104 104 255))))
    (window_chrome (record
      (title_alignment (enum centered))
      (captions (record
        (close_side (enum leading))
        (minimize_side (enum trailing))
        (maximize_side (enum trailing))
        (bank_order (enum minimize_then_maximize))
        (placement (enum title_centered))
        (edge_spacing 3)
        (minimum_extent 1)
        (inner_spacing 4)
        (show_without_activation #f)))
      (minimized_content_height 2)
      (active_title_backdrop (some (record
          (color (213 214 213 255))
          (horizontal_padding 4))))
      (shadow_offset (record
        (x 1)
        (y 1)))))))
  (appearances (record
    (surface (map
      ("generic_frame" (record
        (insets (some (record
            (left 2)
            (top 2)
            (right 2)
            (bottom 2))))
        (normal (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))))
      ("panel" (record
        (insets (some (record
            (left 2)
            (top 2)
            (right 2)
            (bottom 2))))
        (normal (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))))))
    (control (map
      ("button" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "disabled.png")
                (source_insets (some (record
                    (left 5)
                    (top 5)
                    (right 5)
                    (bottom 5))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised-hovered.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))))
      ("checkbox" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "checkbox-disabled.png")
                (source_insets (some (record
                    (left 5)
                    (top 5)
                    (right 5)
                    (bottom 5))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox-pressed.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox-focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox-focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "checkbox-pressed-focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))))
      ("text_input" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("item" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (disabled (some (record
            (content_color (some (104 104 104 255)))
            (insets nil)
            (center_visible nil)
            (patch nil))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch nil))))
          (hovered (some (record
              (content_color (some (255 255 255 255)))
              (insets nil)
              (center_visible nil)
              (patch nil))))
          (pressed (some (record
              (content_color (some (255 255 255 255)))
              (insets nil)
              (center_visible nil)
              (patch nil))))))
        (focused (record
          (normal (some (record
              (content_color (some (255 255 255 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "menu-selection.png")
                  (source_insets nil)
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (255 255 255 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "menu-selection.png")
                  (source_insets nil)
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (255 255 255 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "menu-selection.png")
                  (source_insets nil)
                  (tint nil)))))))))))
      ("combo" (record
        (insets (some (record
            (left 2)
            (top 2)
            (right 2)
            (bottom 2))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "combo-shell.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-shell.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))))
      ("slider_track" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "recessed.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("slider_thumb" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "disabled.png")
                (source_insets (some (record
                    (left 5)
                    (top 5)
                    (right 5)
                    (bottom 5))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised-hovered.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 5)
                      (top 5)
                      (right 5)
                      (bottom 5))))
                  (tint nil)))))))))))
      ("scrollbar_track" (record
        (insets (some (record
            (left 1)
            (top 1)
            (right 1)
            (bottom 1))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "scrollbar-track-disabled.png")
                (source_insets (some (record
                    (left 1)
                    (top 1)
                    (right 1)
                    (bottom 1))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-track.png")
                  (source_insets (some (record
                      (left 1)
                      (top 1)
                      (right 1)
                      (bottom 1))))
                  (tint nil)))))))))))
      ("scrollbar_thumb" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "disabled.png")
                (source_insets (some (record
                    (left 5)
                    (top 5)
                    (right 5)
                    (bottom 5))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb-pressed.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-thumb-pressed.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("close_button" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color (some (0 0 0 0)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "caption-close-disabled.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-close-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("minimize_button" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color (some (0 0 0 0)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "caption-minimize-disabled.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-minimize-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("maximize_button" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color (some (0 0 0 0)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "caption-maximize-disabled.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-maximize-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("restore_button" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (disabled (some (record
            (content_color (some (0 0 0 0)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "caption-restore-disabled.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "caption-restore-pressed.png")
                  (source_insets (some (record
                      (left 4)
                      (top 4)
                      (right 4)
                      (bottom 4))))
                  (tint nil)))))))))))
      ("resize_grip" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (disabled nil)
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "resize-grip.png")
                  (source_insets nil)
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "resize-grip.png")
                  (source_insets nil)
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "resize-grip.png")
                  (source_insets nil)
                  (tint nil)))))))))
        (focused (record
          (normal nil)
          (hovered nil)
          (pressed nil)))))
      ("scrollbar_arrow" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (disabled (some (record
            (content_color (some (136 136 136 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "scrollbar-arrow-disabled.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow-pressed.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "scrollbar-arrow-pressed.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("combo_indicator" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (disabled (some (record
            (content_color (some (0 0 0 0)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "combo-indicator-disabled.png")
                (source_insets (some (record
                    (left 0)
                    (top 0)
                    (right 0)
                    (bottom 0))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator-pressed.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 0)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "combo-indicator-pressed.png")
                  (source_insets (some (record
                      (left 0)
                      (top 0)
                      (right 0)
                      (bottom 0))))
                  (tint nil)))))))))))))
    (menu (map
      ("bar" (record
        (insets (some (record
            (left 1)
            (top 1)
            (right 1)
            (bottom 1))))
        (normal (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-bar.png")
                (source_insets (some (record
                    (left 1)
                    (top 1)
                    (right 1)
                    (bottom 1))))
                (tint nil)))))))
        (hovered nil)
        (pressed nil)
        (focused nil)
        (open nil)
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-bar.png")
                (source_insets (some (record
                    (left 1)
                    (top 1)
                    (right 1)
                    (bottom 1))))
                (tint nil)))))))))
      ("title" (record
        (insets nil)
        (normal nil)
        (hovered nil)
        (pressed nil)
        (focused nil)
        (open (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (disabled nil)))
      ("popup" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (normal (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-popup.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (hovered nil)
        (pressed nil)
        (focused nil)
        (open nil)
        (disabled nil)))
      ("item" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (normal nil)
        (hovered (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (pressed (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (focused (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (open nil)
        (disabled nil)))
      ("choice_popup" (record
        (insets (some (record
            (left 3)
            (top 3)
            (right 3)
            (bottom 3))))
        (normal (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-popup.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (hovered nil)
        (pressed nil)
        (focused nil)
        (open nil)
        (disabled nil)))
      ("choice_item" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (normal nil)
        (hovered (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (pressed (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (focused (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "menu-selection.png")
                (source_insets nil)
                (tint nil)))))))
        (open nil)
        (disabled nil)))))
    (chrome (map
      ("window_frame" (record
        (insets (some (record
            (left 6)
            (top 22)
            (right 6)
            (bottom 6))))
        (base (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame-active.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))))
      ("dialog_frame" (record
        (insets (some (record
            (left 6)
            (top 22)
            (right 6)
            (bottom 6))))
        (base (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame-active.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 6)
                    (top 22)
                    (right 6)
                    (bottom 6))))
                (tint nil)))))))))
      ("title" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 2))))
        (base (some (record
            (content_color (some (104 104 104 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "title-normal.png")
                (source_insets (some (record
                    (left 0)
                    (top 0)
                    (right 0)
                    (bottom 2))))
                (tint nil)))))))
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "title-active.png")
                (source_insets (some (record
                    (left 0)
                    (top 0)
                    (right 0)
                    (bottom 2))))
                (tint nil)))))))
        (disabled (some (record
            (content_color (some (104 104 104 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "title-normal.png")
                (source_insets (some (record
                    (left 0)
                    (top 0)
                    (right 0)
                    (bottom 2))))
                (tint nil)))))))))
      ("window_shadow" (record
        (insets nil)
        (base nil)
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 0 255))))))))
        (disabled nil)))
      ("window_scroll_corner" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (base (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "scroll-corner-inactive.png")
                (source_insets nil)
                (tint nil)))))))
        (active nil)
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "scroll-corner-inactive.png")
                (source_insets nil)
                (tint nil))))))))))))))
