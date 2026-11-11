//! Direct Serde writer; counting and materialization execute the same formatting code.
use super::{Error, Format, Limits};
use serde::ser::{self, Serialize};

/// Executes exactly one traversal with exclusive output state and no intermediate value tree.
pub(super) fn encode<T: Serialize + ?Sized>(value: &T, limits: Limits, format: Format, output: Option<&mut Vec<u8>>) -> Result<usize, Error> {
    let mut serializer = Serializer {
        output,
        length: 0,
        limits,
        format,
        depth: 0,
        nodes: 0,
    };
    value.serialize(&mut serializer)?;
    Ok(serializer.length)
}
/// Private writer shared by nested Serde compound receivers.
struct Serializer<'a> {
    /// None selects counting; successful materialization owns no external device or partial file.
    output: Option<&'a mut Vec<u8>>,
    /// Exact accepted byte count.
    length: usize,
    /// Complete admission policy, checked before writes or recursive descent.
    limits: Limits,
    /// Whitespace is part of admission and deterministic output.
    format: Format,
    /// Number of currently open expression containers.
    depth: usize,
    /// Admitted expression nodes, excluding static record field names.
    nodes: usize,
}
impl Serializer<'_> {
    /// Checks before capacity growth and appends the entire fragment atomically.
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > self.limits.max_bytes.saturating_sub(self.length) {
            return Err(Error::new("S-expression byte limit exceeded"));
        }
        if let Some(output) = &mut self.output {
            if output.capacity() - output.len() < bytes.len() {
                let capacity = (output.len() + bytes.len()).max(output.capacity().saturating_mul(2)).min(self.limits.max_bytes);
                output
                    .try_reserve_exact(capacity - output.len())
                    .map_err(|_| Error::new("S-expression output allocation failed"))?;
            }
            output.extend_from_slice(bytes);
        }
        self.length += bytes.len();
        Ok(())
    }
    /// Bounds a value before Serde descends into its children.
    fn node(&mut self) -> Result<(), Error> {
        if self.depth >= self.limits.max_depth {
            return Err(Error::new("S-expression depth limit exceeded"));
        }
        if self.nodes >= self.limits.max_nodes {
            return Err(Error::new("S-expression node limit exceeded"));
        }
        self.nodes += 1;
        Ok(())
    }
    /// Writes one quoted string, preserving Unicode and escaping only syntax/control characters.
    fn quoted(&mut self, text: &str) -> Result<(), Error> {
        self.write(b"\"")?;
        self.escaped(text)?;
        self.write(b"\"")
    }
    /// Escapes a valid UTF-8 fragment without introducing surrounding quotes.
    fn escaped(&mut self, text: &str) -> Result<(), Error> {
        let mut start = 0;
        for (index, ch) in text.char_indices() {
            let escape = match ch {
                '"' => Some("\\\""),
                '\\' => Some("\\\\"),
                '\n' => Some("\\n"),
                '\r' => Some("\\r"),
                '\t' => Some("\\t"),
                '\0' => Some("\\0"),
                _ => None,
            };
            if escape.is_some() || ch.is_control() {
                self.write(text[start..index].as_bytes())?;
                if let Some(escape) = escape {
                    self.write(escape.as_bytes())?;
                } else {
                    self.write(format!("\\u{{{:x}}}", ch as u32).as_bytes())?;
                }
                start = index + ch.len_utf8();
            }
        }
        self.write(text[start..].as_bytes())
    }
    /// Structural names use bare symbols only when their spelling cannot terminate a token.
    fn name(&mut self, name: &str) -> Result<(), Error> {
        if !name.is_empty()
            && name
                .bytes()
                .all(|b| !b.is_ascii_whitespace() && !b.is_ascii_control() && !b"();\"".contains(&b))
        {
            self.write(name.as_bytes())
        } else {
            self.quoted(name)
        }
    }
    /// Pretty indentation depends only on expression depth, never collection length or addresses.
    fn separator(&mut self, multiline: bool) -> Result<(), Error> {
        if multiline && self.format == Format::Pretty {
            self.write(b"\n")?;
            for _ in 0..self.depth {
                self.write(b"  ")?;
            }
            Ok(())
        } else {
            self.write(b" ")
        }
    }
    /// Opens one admitted expression; callers close all their own delimiters.
    fn open(&mut self, prefix: &[u8]) -> Result<(), Error> {
        self.node()?;
        self.write(prefix)?;
        self.depth += 1;
        Ok(())
    }
    /// Restores depth before recording the final delimiter.
    fn close(&mut self) -> Result<(), Error> {
        self.depth -= 1;
        self.write(b")")
    }
    /// Encodes a numeric scalar with a bounded short temporary representation.
    fn number(&mut self, value: impl std::fmt::Display) -> Result<(), Error> {
        self.node()?;
        self.write(value.to_string().as_bytes())
    }
    /// Floating spellings remain distinguishable from integers, including negative zero.
    fn float(&mut self, value: f64, spelling: String) -> Result<(), Error> {
        self.node()?;
        if value.is_nan() {
            return self.write(b"+nan.0");
        }
        if value.is_infinite() {
            return self.write(if value.is_sign_negative() { b"-inf.0" } else { b"+inf.0" });
        }
        self.write(spelling.as_bytes())?;
        if !spelling.contains(['.', 'e', 'E']) {
            self.write(b".0")?;
        }
        Ok(())
    }
    /// Starts an external variant; payload ownership remains with its Serde caller.
    fn variant(&mut self, name: &str) -> Result<(), Error> {
        self.open(b"(enum ")?;
        self.name(name)
    }
}

/// A sequence, record or map owns the delimiters it opened and its map key/value state.
struct Compound<'a, 'b> {
    /// Exclusive access prevents nested siblings from changing each other's cursors.
    serializer: &'a mut Serializer<'b>,
    /// Number of expression containers opened by this compound, including enum envelopes.
    closes: usize,
    /// Whether at least one list element or association has been written.
    populated: bool,
    /// Record/map associations are indented; scalar lists stay on one line.
    multiline: bool,
    /// A map key was written and must receive exactly one value before the next key or end.
    pending_key: bool,
}
impl Compound<'_, '_> {
    /// Writes one list/tuple element after its deterministic separator.
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        if self.populated {
            self.serializer.separator(false)?;
        }
        self.populated = true;
        value.serialize(&mut *self.serializer)
    }
    /// Writes one named record field; duplicate names are rejected on decoding.
    fn field<T: Serialize + ?Sized>(&mut self, name: &str, value: &T) -> Result<(), Error> {
        self.serializer.separator(true)?;
        self.serializer.write(b"(")?;
        self.serializer.name(name)?;
        self.serializer.write(b" ")?;
        value.serialize(&mut *self.serializer)?;
        self.serializer.write(b")")?;
        self.populated = true;
        Ok(())
    }
    /// Rejects incomplete maps rather than emitting apparently successful truncated syntax.
    fn finish(self) -> Result<(), Error> {
        if self.pending_key {
            return Err(Error::new("map key has no value"));
        }
        for _ in 0..self.closes {
            self.serializer.close()?;
        }
        Ok(())
    }
}

/// Scalar integer methods all use the exact Rust width rather than a lossy f64 intermediary.
macro_rules! integer_methods {
    ($($name:ident:$ty:ty),* $(,)?) => {$(fn $name(self,value:$ty)->Result<(),Error>{self.number(value)})*};
}
impl<'a, 'b> ser::Serializer for &'a mut Serializer<'b> {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Compound<'a, 'b>;
    type SerializeTuple = Compound<'a, 'b>;
    type SerializeTupleStruct = Compound<'a, 'b>;
    type SerializeTupleVariant = Compound<'a, 'b>;
    type SerializeMap = Compound<'a, 'b>;
    type SerializeStruct = Compound<'a, 'b>;
    type SerializeStructVariant = Compound<'a, 'b>;
    integer_methods! {serialize_i8:i8,serialize_i16:i16,serialize_i32:i32,serialize_i64:i64,serialize_i128:i128,serialize_u8:u8,serialize_u16:u16,serialize_u32:u32,serialize_u64:u64,serialize_u128:u128}
    fn serialize_bool(self, value: bool) -> Result<(), Error> {
        self.node()?;
        self.write(if value { b"#t" } else { b"#f" })
    }
    fn serialize_f32(self, value: f32) -> Result<(), Error> {
        self.float(f64::from(value), value.to_string())
    }
    fn serialize_f64(self, value: f64) -> Result<(), Error> {
        self.float(value, value.to_string())
    }
    fn serialize_char(self, value: char) -> Result<(), Error> {
        self.node()?;
        self.write(b"(char ")?;
        self.quoted(value.encode_utf8(&mut [0; 4]))?;
        self.write(b")")
    }
    fn serialize_str(self, value: &str) -> Result<(), Error> {
        self.node()?;
        self.quoted(value)
    }
    fn serialize_bytes(self, value: &[u8]) -> Result<(), Error> {
        self.node()?;
        self.write(b"(bytes \"")?;
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in value {
            self.write(&[HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]])?;
        }
        self.write(b"\")")
    }
    fn serialize_none(self) -> Result<(), Error> {
        self.node()?;
        self.write(b"nil")
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Error> {
        self.open(b"(some ")?;
        value.serialize(&mut *self)?;
        self.close()
    }
    fn serialize_unit(self) -> Result<(), Error> {
        self.node()?;
        self.write(b"unit")
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Error> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(self, _: &'static str, _: u32, variant: &'static str) -> Result<(), Error> {
        self.variant(variant)?;
        self.close()
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Result<(), Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, variant: &'static str, value: &T) -> Result<(), Error> {
        self.variant(variant)?;
        self.write(b" ")?;
        value.serialize(&mut *self)?;
        self.close()
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Error> {
        self.open(b"(")?;
        Ok(Compound {
            serializer: self,
            closes: 1,
            populated: false,
            multiline: false,
            pending_key: false,
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Self::SerializeTupleStruct, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, variant: &'static str, _: usize) -> Result<Self::SerializeTupleVariant, Error> {
        self.variant(variant)?;
        self.write(b" ")?;
        self.open(b"(")?;
        Ok(Compound {
            serializer: self,
            closes: 2,
            populated: false,
            multiline: false,
            pending_key: false,
        })
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Error> {
        self.open(b"(map")?;
        Ok(Compound {
            serializer: self,
            closes: 1,
            populated: false,
            multiline: true,
            pending_key: false,
        })
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, Error> {
        self.open(b"(record")?;
        Ok(Compound {
            serializer: self,
            closes: 1,
            populated: false,
            multiline: true,
            pending_key: false,
        })
    }
    fn serialize_struct_variant(self, _: &'static str, _: u32, variant: &'static str, _: usize) -> Result<Self::SerializeStructVariant, Error> {
        self.variant(variant)?;
        self.write(b" ")?;
        self.open(b"(record")?;
        Ok(Compound {
            serializer: self,
            closes: 2,
            populated: false,
            multiline: true,
            pending_key: false,
        })
    }
    fn collect_str<T: std::fmt::Display + ?Sized>(self, value: &T) -> Result<(), Error> {
        self.node()?;
        self.write(b"\"")?;
        let mut output = TextWriter { serializer: self, error: None };
        if std::fmt::write(&mut output, format_args!("{value}")).is_err() {
            return Err(output.error.unwrap_or_else(|| Error::new("text formatting failed")));
        }
        output.serializer.write(b"\"")
    }
}
macro_rules! sequence {
    ($trait:ident,$method:ident) => {
        impl ser::$trait for Compound<'_, '_> {
            type Ok = ();
            type Error = Error;
            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                self.element(value)
            }
            fn end(self) -> Result<(), Error> {
                self.finish()
            }
        }
    };
}
sequence!(SerializeSeq, serialize_element);
sequence!(SerializeTuple, serialize_element);
sequence!(SerializeTupleStruct, serialize_field);
sequence!(SerializeTupleVariant, serialize_field);
impl ser::SerializeMap for Compound<'_, '_> {
    type Ok = ();
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        if self.pending_key {
            return Err(Error::new("map key has no value"));
        }
        self.serializer.separator(self.multiline)?;
        self.serializer.write(b"(")?;
        key.serialize(&mut *self.serializer)?;
        self.serializer.write(b" ")?;
        self.pending_key = true;
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        if !self.pending_key {
            return Err(Error::new("map value has no key"));
        }
        value.serialize(&mut *self.serializer)?;
        self.serializer.write(b")")?;
        self.pending_key = false;
        self.populated = true;
        Ok(())
    }
    fn end(self) -> Result<(), Error> {
        self.finish()
    }
}
impl ser::SerializeStruct for Compound<'_, '_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<(), Error> {
        self.field(key, value)
    }
    fn end(self) -> Result<(), Error> {
        self.finish()
    }
}
impl ser::SerializeStructVariant for Compound<'_, '_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<(), Error> {
        self.field(key, value)
    }
    fn end(self) -> Result<(), Error> {
        self.finish()
    }
}

/// Streams Display fragments through escaping and admission without first allocating a String.
struct TextWriter<'a, 'b> {
    /// The same bounded output used by every other scalar.
    serializer: &'a mut Serializer<'b>,
    /// Preserves the concrete byte/allocation error across fmt's erased error marker.
    error: Option<Error>,
}
impl std::fmt::Write for TextWriter<'_, '_> {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        match self.serializer.escaped(value) {
            Ok(()) => Ok(()),
            Err(error) => {
                self.error = Some(error);
                Err(std::fmt::Error)
            }
        }
    }
}
