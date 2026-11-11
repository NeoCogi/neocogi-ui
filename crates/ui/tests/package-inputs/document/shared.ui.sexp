(record
  (version 7)
  (name "shared queues")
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
          (key "first")
          (widget (enum Button (record
              (text "first"))))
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
          (key "second")
          (widget (enum Button (record
              (text "second"))))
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
          (children ()))))))))
  (outputs ()))
