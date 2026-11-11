(record
  (version 7)
  (name "all public contracts")
  (root (record
    (key "root")
    (widget (enum Linear (record
        (direction (enum Down))
        (cross (enum Stretch)))))
    (style (record
      (options nil)
      (font nil)
      (icon nil)
      (image nil)
      (fit_image #f)))
    (children ((record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "button")
          (widget (enum Button (record
              (text "button"))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "check")
          (widget (enum Checkbox (record
              (text "check")
              (checked #f))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "text")
          (widget (enum Textbox (record
              (text ""))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "slider")
          (widget (enum Slider (record
              (value 0.0)
              (low 0.0)
              (high 1.0)
              (step 0.0)
              (precision 1))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "scroll")
          (widget (enum Scrollbar (record
              (vertical #t)
              (viewport 10)
              (content 100)
              (offset 0))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "split")
          (widget (enum Split (record
              (vertical #f)
              (position 10)
              (minimum_first 0)
              (minimum_second 0)
              (handle 4))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "combo")
          (widget (enum Combo (record
              (labels ("a"))
              (selected nil)
              (placeholder ""))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ())))) (record
        (edge (enum Linear (record
            (main (enum Content))
            (cross nil))))
        (node (record
          (key "disclosure")
          (widget (enum Disclosure (record
              (text "details")
              (tree #f)
              (expanded #f))))
          (style (record
            (options nil)
            (font nil)
            (icon nil)
            (image nil)
            (fit_image #f)))
          (children ()))))))))
  (outputs ((record
      (name "save")
      (node "button")) (record
      (name "type")
      (node "check")) (record
      (name "quote\"\n// x")
      (node "text")) (record
      (name "value")
      (node "slider")) (record
      (name "pixel-offset")
      (node "scroll")) (record
      (name "pixel_offset")
      (node "split")) (record
      (name "selection")
      (node "combo")))))
