(record
  (schema_version 2)
  (name "Windows 95")
  (fonts (some (record
      (texture_width 512)
      (texture_height 256)
      (body (record
        (path "../../assets/NORMAL.ttf")
        (size 12)))
      (small (record
        (path "../../assets/NORMAL.ttf")
        (size 10)))
      (title (record
        (path "../../assets/BOLD.ttf")
        (size 12)))
      (heading (record
        (path "../../assets/NORMAL.ttf")
        (size 18)))
      (mono (record
        (path "../../assets/CONSOLE.ttf")
        (size 14))))))
  (icons (some (record
      (close (record
        (path "../../assets/CLOSE.png")))
      (expand (record
        (path "../../assets/PLUS.png")))
      (collapse (record
        (path "../../assets/MINUS.png")))
      (check (record
        (path "../../assets/CHECK.png")))
      (expand_down (record
        (path "icon-expand-down.png")))
      (open_folder (record
        (path "../../assets/OPEN_FOLDER_16.png")))
      (closed_folder (record
        (path "../../assets/CLOSED_FOLDER_16.png")))
      (file (record
        (path "../../assets/FILE_16.png"))))))
  (skin (record
    (metrics (record
      (default_cell_width 96)
      (padding 4)
      (window_content_insets (record
        (left 0)
        (top 0)
        (right 0)
        (bottom 0)))
      (window_scroll_layout "independent")
      (spacing 4)
      (indent 16)
      (title_height 20)
      (window_border (record
        (left 4)
        (top 4)
        (right 4)
        (bottom 4)))
      (scrollbar_size 16)
      (scrollbar_mode "end_buttons_proportional")
      (thumb_size 16)
      (combo_indicator_width 16)
      (combo_padding (record
        (left 2)
        (top 1)
        (right 2)
        (bottom 1)))
      (combo_row_padding (record
        (left 1)
        (top 0)
        (right 1)
        (bottom 0)))
      (resize_grip_frame_overlap 0)))
    (fallback_frame_insets (record
      (left 2)
      (top 2)
      (right 2)
      (bottom 2)))
    (palette (record
      (text (0 0 0 255))
      (border (0 0 0 255))
      (window_background (192 192 192 255))
      (title_background (128 128 128 255))
      (title_foreground (255 255 255 255))
      (panel_background (192 192 192 255))
      (button (192 192 192 255))
      (button_hovered (208 208 208 255))
      (input (255 255 255 255))
      (input_hovered (255 255 255 255))
      (scrollbar_track (192 192 192 255))
      (scrollbar_thumb (192 192 192 255))
      (control_focus (0 0 128 255))
      (selection_background (0 0 128 255))
      (selection_foreground (255 255 255 255))
      (window_active (0 0 128 255))
      (menu_foreground (0 0 0 255))
      (menu_background (192 192 192 255))
      (disabled_background (208 208 208 255))
      (disabled_foreground (128 128 128 255))
      (disabled_title_foreground (192 192 192 255))))
    (window_chrome (record
      (title_alignment (enum leading))
      (captions (record
        (close_side (enum trailing))
        (minimize_side (enum trailing))
        (maximize_side (enum trailing))
        (bank_order (enum maximize_then_minimize))
        (placement (enum title_centered))
        (edge_spacing 2)
        (minimum_extent 0)
        (inner_spacing 0)
        (show_without_activation #t)))
      (minimized_content_height 2)
      (active_title_backdrop nil)
      (shadow_offset (record
        (x 0)
        (y 0)))))))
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
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint nil)))))))
        (disabled nil)))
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
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint nil)))))))
        (disabled nil)))))
    (control (map
      ("button" (record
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
                (path "disabled.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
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
                  (path "focused.png")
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
                  (path "focused.png")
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
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("checkbox" (record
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
                (path "recessed.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint (some (160 160 160 255)))))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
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
                  (path "recessed.png")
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
                  (path "pressed.png")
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
                  (path "recessed-focused.png")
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
                  (path "recessed-focused.png")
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
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("text_input" (record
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
                (path "recessed.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint (some (160 160 160 255)))))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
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
                  (path "recessed.png")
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
                  (path "recessed.png")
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
                  (path "recessed-focused.png")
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
                  (path "recessed-focused.png")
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
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("combo" (record
        (insets (some (record
            (left 2)
            (top 2)
            (right 2)
            (bottom 2))))
        (disabled (some (record
            (content_color (some (128 128 128 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "disabled.png")
                (source_insets (some (record
                    (left 3)
                    (top 3)
                    (right 3)
                    (bottom 3))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))))
      ("slider_track" (record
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
                (path "recessed.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint (some (160 160 160 255)))))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "recessed.png")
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
                  (path "recessed.png")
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
                  (path "recessed.png")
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
                  (path "recessed-focused.png")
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
                  (path "recessed-focused.png")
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
                  (path "recessed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("slider_thumb" (record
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
                (path "disabled.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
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
                  (path "focused.png")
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
                  (path "focused.png")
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
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("scrollbar_thumb" (record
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
                (path "disabled.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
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
                  (path "focused.png")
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
                  (path "focused.png")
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
                  (path "pressed-focused.png")
                  (source_insets (some (record
                      (left 3)
                      (top 3)
                      (right 3)
                      (bottom 3))))
                  (tint nil)))))))))))
      ("close_button" (record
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
                (path "raised.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal nil)
          (hovered nil)
          (pressed nil)))))
      ("minimize_button" (record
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
                (path "raised.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal nil)
          (hovered nil)
          (pressed nil)))))
      ("maximize_button" (record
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
                (path "raised.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal nil)
          (hovered nil)
          (pressed nil)))))
      ("restore_button" (record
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
                (path "raised.png")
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
                  (path "raised.png")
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
                  (path "raised-hovered.png")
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
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal nil)
          (hovered nil)
          (pressed nil)))))
      ("resize_grip" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 0 0))))))))
        (enabled (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))))
        (focused (record
          (normal (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))
          (hovered (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))
          (pressed (some (record
              (content_color nil)
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "solid")
                  (color (0 0 0 0))))))))))))
      ("combo_indicator" (record
        (insets (some (record
            (left 2)
            (top 2)
            (right 2)
            (bottom 2))))
        (disabled (some (record
            (content_color (some (128 128 128 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "raised.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint nil)))))))
        (enabled (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))
        (focused (record
          (normal (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (hovered (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "raised.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))
          (pressed (some (record
              (content_color (some (0 0 0 255)))
              (insets nil)
              (center_visible nil)
              (patch (some (record
                  (type "image")
                  (path "pressed.png")
                  (source_insets (some (record
                      (left 2)
                      (top 2)
                      (right 2)
                      (bottom 2))))
                  (tint nil)))))))))))))
    (menu (map
      ("popup" (record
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
                (path "raised.png")
                (source_insets (some (record
                    (left 2)
                    (top 2)
                    (right 2)
                    (bottom 2))))
                (tint nil)))))))
        (hovered nil)
        (pressed nil)
        (focused nil)
        (open nil)
        (disabled nil)))
      ("choice_popup" (record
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
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))
        (hovered (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))
        (pressed (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))
        (focused (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))
        (open (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "framed")
                (border (0 0 0 255))
                (center (255 255 255 255))))))))))
      ("choice_item" (record
        (insets (some (record
            (left 0)
            (top 0)
            (right 0)
            (bottom 0))))
        (normal (some (record
            (content_color (some (0 0 0 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (255 255 255 255))))))))
        (hovered (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 128 255))))))))
        (pressed (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 128 255))))))))
        (focused (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 128 255))))))))
        (open (some (record
            (content_color (some (255 255 255 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (0 0 128 255))))))))
        (disabled (some (record
            (content_color (some (128 128 128 255)))
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "solid")
                (color (255 255 255 255))))))))))))
    (chrome (map
      ("window_frame" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (base (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame-active.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint (some (240 240 240 255)))))))))))
      ("dialog_frame" (record
        (insets (some (record
            (left 4)
            (top 4)
            (right 4)
            (bottom 4))))
        (base (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (active (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame-active.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint nil)))))))
        (disabled (some (record
            (content_color nil)
            (insets nil)
            (center_visible nil)
            (patch (some (record
                (type "image")
                (path "window-frame.png")
                (source_insets (some (record
                    (left 4)
                    (top 4)
                    (right 4)
                    (bottom 4))))
                (tint (some (240 240 240 255))))))))))))))))
