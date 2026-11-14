//! Borrowed model admission before a provider can allocate encoded document buffers.
//!
//! Raw UTF-8 and opaque bytes are lower bounds for both saved formats. This is
//! application resource policy, not wire measurement: the selected provider still
//! checks exact framing, escaping, cumulative values and final encoded bytes.
use super::{Document, Node, WidgetSpec, MAX_DEPTH, MAX_NODES};

/// One traversal's remaining payload budget and ownership-tree count.
struct Admission {
    /// Raw payload allowance; subtracting admits without integer overflow.
    remaining: usize,
    /// Nodes already visited; recursion never exceeds the authored domain.
    nodes: usize,
}
impl Admission {
    /// Rejects before copying any part of an oversized borrowed field.
    fn bytes(&mut self, count: usize) -> Result<(), String> {
        self.remaining = self.remaining.checked_sub(count).ok_or("UI document exceeds the byte limit")?;
        Ok(())
    }
    /// Visits only bounded ownership paths and concrete model fields.
    fn node(&mut self, node: &Node, depth: usize) -> Result<(), String> {
        if depth >= MAX_DEPTH || self.nodes >= MAX_NODES {
            return Err("UI ownership tree exceeds its limits".into());
        }
        self.nodes += 1;
        self.bytes(node.key.len())?;
        for value in [&node.style.font, &node.style.icon, &node.style.image].into_iter().flatten() {
            self.bytes(value.len())?;
        }
        use WidgetSpec::*;
        match &node.widget {
            Button { text }
            | Checkbox { text, .. }
            | Textbox { text }
            | TextBlock { text, .. }
            | TextArea { text, .. }
            | ColorSwatch { text, .. }
            | ListItem { text }
            | ListBox { text }
            | Disclosure { text, .. } => self.bytes(text.len())?,
            Combo { labels, placeholder, .. } => {
                self.bytes(placeholder.len())?;
                for label in labels {
                    self.bytes(label.len())?;
                }
            }
            Custom { kind, settings } => {
                neocogi_ui_contracts::design::validate_settings_size(settings)?;
                self.bytes(kind.len())?;
                self.bytes(settings.len())?;
            }
            Slider { .. } | Number { .. } | Scrollbar { .. } | Linear { .. } | Grid { .. } | Split { .. } | Scroll { .. } | Form { .. } => {}
        }
        for child in &node.children {
            self.node(&child.node, depth + 1)?;
        }
        Ok(())
    }
}
impl Document {
    /// Rejects impossible raw payloads without allocation proportional to their size.
    /// Exact provider checks remain authoritative after this conservative lower bound.
    pub(crate) fn admit_payload(&self, limit: usize) -> Result<(), String> {
        if self.outputs.len() > MAX_NODES {
            return Err("UI document has too many display labels".into());
        }
        let mut admission = Admission { remaining: limit, nodes: 0 };
        admission.bytes(self.name.len())?;
        admission.node(&self.root, 0)?;
        for output in &self.outputs {
            admission.bytes(output.name.len())?;
            admission.bytes(output.node.len())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Output, VERSION, Wrapping};

    /// The raw-byte lower bound includes UTF-8 in every string-bearing constructor.
    #[test]
    fn every_text_constructor_has_the_same_raw_payload_boundary() {
        let text = "écho".to_owned();
        for widget in [
            WidgetSpec::Button { text: text.clone() },
            WidgetSpec::Checkbox { text: text.clone(), checked: false },
            WidgetSpec::Textbox { text: text.clone() },
            WidgetSpec::TextBlock {
                text: text.clone(),
                wrapping: Wrapping::None,
            },
            WidgetSpec::TextArea {
                text: text.clone(),
                wrapping: Wrapping::None,
                scrolling: false,
            },
            WidgetSpec::ColorSwatch { text: text.clone(), rgba: 0 },
            WidgetSpec::ListItem { text: text.clone() },
            WidgetSpec::ListBox { text: text.clone() },
            WidgetSpec::Disclosure {
                text: text.clone(),
                tree: false,
                expanded: true,
            },
        ] {
            let document = Document {
                version: VERSION,
                name: String::new(),
                root: Node::new("n", widget),
                outputs: vec![],
            };
            assert!(document.admit_payload(1 + text.len()).is_ok());
            assert!(document.admit_payload(text.len()).is_err());
        }
    }

    /// Metadata, resource names, choice text and opaque bytes share one allowance.
    #[test]
    fn aggregate_payloads_and_custom_settings_are_bounded_before_encoding() {
        let mut document = Document {
            version: VERSION,
            name: "a".into(),
            root: Node::new(
                "n",
                WidgetSpec::Combo {
                    labels: vec!["é".into(), "x".into()],
                    selected: None,
                    placeholder: "p".into(),
                },
            ),
            outputs: vec![Output { name: "o".into(), node: "n".into() }],
        };
        document.root.style.font = Some("f".into());
        document.root.style.icon = Some("i".into());
        document.root.style.image = Some("r".into());
        assert!(document.admit_payload(11).is_ok());
        assert!(document.admit_payload(10).is_err());
        document.root.widget = WidgetSpec::Custom {
            kind: "kind".into(),
            settings: vec![0; 32],
        };
        assert!(document.admit_payload(43).is_ok());
        assert!(document.admit_payload(42).is_err());
        if let WidgetSpec::Custom { settings, .. } = &mut document.root.widget {
            settings.resize(neocogi_ui_contracts::design::MAX_SETTINGS_BYTES + 1, 0);
        }
        assert!(document.admit_payload(usize::MAX).is_err());
    }
}
