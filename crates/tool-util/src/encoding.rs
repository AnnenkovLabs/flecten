//! Telling text from binary and reading and writing the encodings of text files.

pub use fl_base::encoding::{
    Decoded, Detected, Encoding, SAMPLE_BYTES, decode_file_bytes, detect_encoding,
    encode_file_text, sample_file,
};
