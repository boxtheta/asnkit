// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The Rust code asnkit-gen-rust-codec makes from compiled
//! specifications: the files in `tests/generated` are what it makes now,
//! and they are built here and used. The vectors of `tests/vectors` are
//! in `tests/vectors`, which is a crate of its own.
//!
//! To make them again after a change of the plugin:
//!
//!   UPDATE_GENERATED=1 cargo test -p asnkit-gen-rust-codec --test generated

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;

use asnkit_gen_rust_codec::{Encoding, Integer, Options, generate};
use asnkitrt::container::Checks;
use asnkitrt::runtime::{self, Specification};
use asnkitrt::types::Codec;
use asnkitrt::wire;

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/depth.rs"]
mod depth;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/otps.rs"]
mod otps;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/rfc5280.rs"]
mod rfc5280;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/shapes.rs"]
mod shapes;

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/depth_ber.rs"]
mod depth_ber;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/depth_uper.rs"]
mod depth_uper;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/rfc5280_ber.rs"]
mod rfc5280_ber;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/rfc5280_uper.rs"]
mod rfc5280_uper;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/shapes_ber.rs"]
mod shapes_ber;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "generated/shapes_uper.rs"]
mod shapes_uper;

/// Counts the allocations of each thread, as the tests run in threads of
/// their own.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));

        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// How many allocations `f` makes on this thread.
fn allocations(f: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.with(Cell::get);

    f();

    ALLOCATIONS.with(Cell::get) - before
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn is_current(asni: &str, generated: &str, options: Options) {
    is_current_of(&fs::read(root().join(asni)).unwrap(), generated, options);
}

fn is_current_of(data: &[u8], generated: &str, options: Options) {
    let (text, _) = generate(data, options).unwrap();
    let path = root().join(generated);

    if std::env::var_os("UPDATE_GENERATED").is_some() {
        fs::write(&path, &text).unwrap();
    }

    assert!(
        fs::read_to_string(&path).unwrap() == text,
        "{generated} is not what the plugin makes: run the tests with UPDATE_GENERATED=1."
    );
}

#[test]
fn the_generated_files_are_current() {
    for codec in [Encoding::Ber, Encoding::Der, Encoding::Uper] {
        let suffix = if codec == Encoding::Der {
            String::new()
        } else {
            format!("_{}", codec.name())
        };
        is_current(
            "../../examples/compiled/rfc5280.asni",
            &format!("tests/generated/rfc5280{suffix}.rs"),
            Options {
                codec,
                integer: Integer::Big,
                ..Options::default()
            },
        );
        is_current(
            "../asnkit-gen-rust/tests/generated/shapes.asni",
            &format!("tests/generated/shapes{suffix}.rs"),
            Options {
                codec,
                skip_unsupported: true,
                ..Options::default()
            },
        );
        is_current_of(
            &depth_asni(),
            &format!("tests/generated/depth{suffix}.rs"),
            Options {
                codec,
                ..Options::default()
            },
        );
    }
    is_current(
        "../asnkit-gen-rust/tests/generated/otps.asni",
        "tests/generated/otps.rs",
        Options {
            codec: Encoding::Der,
            ..Options::default()
        },
    );
    is_current(
        "../asnkit-gen-rust/tests/generated/shapes.asni",
        "tests/generated/shapes_no_std.rs",
        Options {
            codec: Encoding::Uper,
            skip_unsupported: true,
            no_std: true,
            ..Options::default()
        },
    );
}

#[test]
fn what_is_not_supported_is_an_error_unless_it_is_skipped() {
    let data = fs::read(root().join("../asnkit-gen-rust/tests/generated/shapes.asni")).unwrap();
    let error = generate(&data, Options::default()).unwrap_err();

    assert!(error.0.contains("Shapes.Builtins"), "{error}");
    assert!(error.0.contains("REAL"), "{error}");

    let (text, _) = generate(
        &data,
        Options {
            skip_unsupported: true,
            ..Options::default()
        },
    )
    .unwrap();

    assert!(text.contains("//   Shapes.Builtins (REAL)"));
    assert!(!text.contains("pub struct Builtins"));
}

/// CHARACTER STRING is not supported yet: a type that is or holds one is
/// an error, or is left out with the rest generated.
#[test]
fn a_character_string_is_not_supported_yet() {
    let data = fs::read(root().join("../../tests/files/character_string.asni")).unwrap();
    let error = generate(&data, Options::default()).unwrap_err();

    assert!(error.0.contains("CHARACTER STRING"), "{error}");

    let (text, _) = generate(
        &data,
        Options {
            skip_unsupported: true,
            ..Options::default()
        },
    )
    .unwrap();

    assert!(text.contains("//   CharacterStrings.Members (CHARACTER STRING)"));
    assert!(!text.contains("pub struct Members"));
    assert!(text.contains("Number"));
}

/// A SEQUENCE OF or SET OF of itself, with no SEQUENCE, SET or CHOICE
/// between, has no type in Rust: it is an error, or is left out with what
/// holds it, and never a stack overflow. One with a SEQUENCE or a CHOICE
/// between is made.
#[test]
fn a_list_of_itself_is_not_supported_yet() {
    let asni = asnkit_compiler::compile_to_asni(&asnkit_compiler::Input::String(
        "Lists DEFINITIONS AUTOMATIC TAGS ::= BEGIN
         Itself ::= SEQUENCE OF Itself
         Nested ::= SEQUENCE OF SET SIZE (1..4) OF Nested
         One ::= SEQUENCE OF Other
         Other ::= SET OF One
         Holder ::= SEQUENCE { lists Itself }
         Tree ::= SEQUENCE { children SEQUENCE OF Tree }
         Json ::= CHOICE { array SEQUENCE OF Json, number INTEGER }
         END"
        .to_string(),
    ))
    .unwrap();

    for codec in [Encoding::Ber, Encoding::Der, Encoding::Uper] {
        let options = Options {
            codec,
            ..Options::default()
        };
        let error = generate(&asni, options).unwrap_err();

        assert_eq!(
            error.0,
            "The type Lists.Itself is or holds a SEQUENCE OF or SET OF of itself, which the plugin does not support yet."
        );

        let (text, _) = generate(
            &asni,
            Options {
                skip_unsupported: true,
                ..options
            },
        )
        .unwrap();

        for name in ["Itself", "Nested", "One", "Other", "Holder"] {
            assert!(
                text.contains(&format!(
                    "//   Lists.{name} (a SEQUENCE OF or SET OF of itself)"
                )),
                "{name}"
            );
        }

        assert!(!text.contains("pub struct Holder"));
        assert!(text.contains("pub struct Tree"));
        assert!(text.contains("pub enum Json"));
    }
}

fn certificates() -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<_> = fs::read_dir(root().join("../asnkitrt-rs/tests/fixtures/x509"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "der"))
        .map(|path| {
            (
                path.file_stem().unwrap().to_string_lossy().into_owned(),
                fs::read(path).unwrap(),
            )
        })
        .collect();

    found.sort();
    assert!(found.len() >= 30);

    found
}

#[test]
fn the_certificates_of_openssl_come_back_as_they_were_without_allocating() {
    let mut out = vec![0u8; 16384];

    for (name, data) in certificates() {
        let mut length = 0;
        let count = allocations(|| {
            let certificate = rfc5280::Certificate::decode_der(&data)
                .unwrap_or_else(|error| panic!("{name}: {error}"));

            length = certificate.encode_der(&mut out).unwrap();
        });

        assert_eq!(&out[..length], &data[..], "{name}");
        assert_eq!(count, 0, "{name}: decoding and encoding allocate");
    }
}

#[test]
fn the_certificates_are_what_the_runtime_makes_of_them() {
    let asni = fs::read(root().join("../../examples/compiled/rfc5280.asni")).unwrap();
    let der =
        Specification::from_asni(&asni, &Checks::default(), runtime::Options::new(Codec::Der))
            .unwrap();
    for codec in [Codec::Ber, Codec::Der, Codec::Uper] {
        let specification =
            Specification::from_asni(&asni, &Checks::default(), runtime::Options::new(codec))
                .unwrap();
        for (name, data) in certificates() {
            let value = der.decode("Certificate", &data).unwrap();
            let encoded = specification.encode("Certificate", &value).unwrap();
            let mut out = vec![0; encoded.len()];
            let count = allocations(|| {
                let length = match codec {
                    Codec::Ber => {
                        let v = rfc5280_ber::Certificate::decode_ber(&encoded).unwrap();
                        assert_eq!(v.ber_len().unwrap(), encoded.len());
                        v.encode_ber(&mut out).unwrap()
                    }
                    Codec::Der => {
                        let v = rfc5280::Certificate::decode_der(&encoded).unwrap();
                        assert_eq!(v.der_len().unwrap(), encoded.len());
                        v.encode_der(&mut out).unwrap()
                    }
                    _ => {
                        let v = rfc5280_uper::Certificate::decode_uper(&encoded).unwrap();
                        assert_eq!(v.uper_len().unwrap(), encoded.len());
                        v.encode_uper(&mut out).unwrap()
                    }
                };
                assert_eq!(length, encoded.len());
            });
            assert_eq!(count, 0, "{name} {codec:?}");
            assert_eq!(out, encoded, "{name} {codec:?}");
        }
    }
}

#[test]
fn a_value_tells_the_size_of_the_buffer_it_needs() {
    let data = &certificates()[0].1;
    let certificate = rfc5280::Certificate::decode_der(data).unwrap();
    let mut small = [0u8; 10];

    assert_eq!(
        certificate.encode_der(&mut small),
        Err(wire::Error::BufferTooSmall(data.len()))
    );
    assert_eq!(certificate.der_len().unwrap(), data.len());
}

/// The specification of shapes, loaded by the runtime for a codec.
fn runtime_shapes(codec: Codec) -> Specification {
    let asni = fs::read(root().join("../asnkit-gen-rust/tests/generated/shapes.asni")).unwrap();

    Specification::from_asni(&asni, &Checks::default(), runtime::Options::new(codec)).unwrap()
}

trait RoundTrip<'a>: Sized {
    const CODEC: Codec;
    fn encoded(&self) -> wire::Result<Vec<u8>>;
    fn decoded(data: &'a [u8]) -> wire::Result<Self>;
}

macro_rules! round_trip {
    ($codec:ident, $encode:ident, $decode:ident, $($ty:ty),+ $(,)?) => {
        $(impl<'a> RoundTrip<'a> for $ty {
            const CODEC: Codec = Codec::$codec;
            fn encoded(&self) -> wire::Result<Vec<u8>> { self.$encode() }
            fn decoded(data: &'a [u8]) -> wire::Result<Self> { Self::$decode(data) }
        })+
    };
}

round_trip!(
    Ber,
    to_ber,
    decode_ber,
    shapes_ber::Keywords<'a>,
    shapes_ber::Sizes,
    shapes_ber::Shape<'a>,
    shapes_ber::Tree,
    shapes_ber::Defaults<'a>,
    shapes_ber::Extensible<'a>,
    shapes_ber::Outer<'a>,
    shapes_ber::Named<'a>
);
round_trip!(
    Der,
    to_der,
    decode_der,
    shapes::Keywords<'a>,
    shapes::Sizes,
    shapes::Shape<'a>,
    shapes::Tree,
    shapes::Defaults<'a>,
    shapes::Extensible<'a>,
    shapes::Outer<'a>,
    shapes::Named<'a>
);
round_trip!(
    Uper,
    to_uper,
    decode_uper,
    shapes_uper::Keywords<'a>,
    shapes_uper::Sizes,
    shapes_uper::Shape<'a>,
    shapes_uper::Tree,
    shapes_uper::Defaults<'a>,
    shapes_uper::Extensible<'a>,
    shapes_uper::Outer<'a>,
    shapes_uper::Named<'a>
);

fn comes_back<'a, T: RoundTrip<'a> + PartialEq + std::fmt::Debug>(name: &str, value: &T) {
    let encoded = Box::leak(value.encoded().unwrap().into_boxed_slice());
    assert_eq!(&T::decoded(encoded).unwrap(), value, "{name}");
    let specification = runtime_shapes(T::CODEC);
    let decoded = specification.decode(name, encoded).unwrap();
    assert_eq!(
        specification.encode(name, &decoded).unwrap(),
        encoded,
        "{name}"
    );
}

macro_rules! shape_tests {
    ($name:ident, $module:ident) => {
        #[test]
        fn $name() {
            use $module::*;

            comes_back(
                "Keywords",
                &Keywords {
                    r#type: 7,
                    self_: true,
                    r#match: Some("übermatch".into()),
                    foo_bar: -100,
                    foo_bar_2: 65535,
                    crate_: (),
                },
            );
            comes_back(
                "Sizes",
                &Sizes {
                    a: 1,
                    b: 70000,
                    c: 5_000_000_000,
                    d: -1,
                    e: -30000,
                    f: -3_000_000_000,
                    g: i64::MIN,
                    h: i64::MAX,
                },
            );

            let many = [
                Shape::Circle(3),
                Shape::Nothing(()),
                Shape::Named("ring".into()),
            ];

            for shape in [
                Shape::Circle(100),
                Shape::Square(ShapeSquare {
                    side: 1,
                    color: Some(Color::Violet),
                }),
                Shape::Square(ShapeSquare {
                    side: 1,
                    color: Some(Color::Green),
                }),
                Shape::Many(wire::SequenceOf::new(&many)),
                Shape::Octets(wire::Octets::new(&[0, 1, 2, 0xff])),
            ] {
                comes_back("Shape", &shape);
            }

            comes_back(
                "Tree",
                &Tree {
                    value: 1,
                    left: Some(Box::new(Tree {
                        value: 2,
                        left: None,
                        right: Some(Box::new(Node::Leaf(3))),
                    })),
                    right: Some(Box::new(Node::Tree(Box::new(Tree {
                        value: 4,
                        left: None,
                        right: None,
                    })))),
                },
            );

            let list = [1, 2, 9];

            for defaults in [
                Defaults {
                    count: 3,
                    enabled: true,
                    color: Color::Green,
                    list: None,
                    anything: None,
                },
                Defaults {
                    count: 10,
                    enabled: false,
                    color: Color::DarkBlue,
                    list: Some(wire::SequenceOf::new(&list)),
                    anything: Some(Any { x: 1 }),
                },
            ] {
                comes_back("Defaults", &defaults);
            }

            for extensible in [
                Extensible {
                    first: 1,
                    second: None,
                    third: None,
                    fourth: None,
                },
                Extensible {
                    first: 1,
                    second: Some(2),
                    third: Some(3),
                    fourth: Some("four".into()),
                },
            ] {
                comes_back("Extensible", &extensible);
            }

            let list = [OuterListItem { value: 2 }, OuterListItem { value: 0 }];

            comes_back(
                "Outer",
                &Outer {
                    inner: OuterInner2 { value: 1 },
                    list: wire::SequenceOf::new(&list),
                    choice: OuterChoice::B(OuterChoiceB { value: 3 }),
                },
            );

            // The first flags are the default.
            const PERMISSIONS: [u8; Permissions::BYTES] =
                Permissions::bytes(&[Permissions::READ, Permissions::EXECUTE]);

            for flags in [&[0x80], &[0x40]] {
                comes_back(
                    "Named",
                    &Named {
                        permissions: Permissions::from_bytes(&PERMISSIONS),
                        flags: NamedFlags::from_bytes(flags),
                        level: level::HIGH as Level,
                        version: Named::VERSION_V2,
                        big: Named::BIG_LOTS,
                        mode: NamedMode::Fast(NamedMode::FAST_SLOW),
                    },
                );
            }
        }
    };
}
shape_tests!(der_shapes_come_back, shapes);
shape_tests!(ber_shapes_come_back, shapes_ber);
shape_tests!(uper_shapes_come_back, shapes_uper);

#[test]
fn der_sorts_a_set_of() {
    use shapes::*;

    let pairs = [
        PairsItem { a: 9, b: true },
        PairsItem { a: 1, b: false },
        PairsItem { a: 1, b: true },
    ];
    let value = wire::SequenceOf::new(&pairs);
    let der = encode(|out| pairs::encode_der(&value, out));
    let ber_pairs = pairs.map(|p| shapes_ber::PairsItem { a: p.a, b: p.b });
    let ber_value = wire::SequenceOf::new(&ber_pairs);
    let ber = encode(|out| shapes_ber::pairs::encode_ber(&ber_value, out));
    let decoded = pairs::decode_der(&der).unwrap();
    let order: Vec<(u8, bool)> = decoded.iter().map(|pair| (pair.a, pair.b)).collect();

    assert_eq!(order, [(1, false), (1, true), (9, true)]);
    // BER keeps the order, which DER does not decode.
    assert_ne!(ber, der);
    assert!(pairs::decode_der(&ber).is_err());
    assert_eq!(shapes_ber::pairs::decode_ber(&ber).unwrap(), ber_value);

    let specification = runtime_shapes(Codec::Der);

    assert_eq!(
        specification
            .encode("Pairs", &specification.decode("Pairs", &der).unwrap())
            .unwrap(),
        der
    );
}

fn encode(f: impl Fn(&mut [u8]) -> wire::Result<usize>) -> Vec<u8> {
    let mut out = vec![0; 1024];
    let length = f(&mut out).unwrap();

    out.truncate(length);
    out
}

#[test]
fn der_leaves_out_defaults_and_does_not_decode_them() {
    use shapes::*;

    let value = Defaults {
        count: 3,
        enabled: true,
        color: Color::Green,
        list: None,
        anything: None,
    };

    assert_eq!(value.to_der().unwrap(), [0x30, 0x00]);
    // With the count of its default.
    assert!(Defaults::decode_der(&[0x30, 0x03, 0x80, 0x01, 0x03]).is_err());
    assert_eq!(
        shapes_ber::Defaults::decode_ber(&[0x30, 0x03, 0x80, 0x01, 0x03])
            .unwrap()
            .count,
        value.count
    );
}

#[test]
fn deep_data_is_an_error_and_not_a_crash() {
    // Each byte is a tree on the left of another, as deep as there are.
    let deep = vec![0xff; 100_000];

    assert!(shapes_uper::Tree::decode_uper(&deep).is_err());

    // In BER, a [1] of a [1] of ...
    let mut ber = Vec::new();

    for _ in 0..10_000 {
        ber.extend_from_slice(&[0x30, 0x80, 0xa1, 0x80]);
    }

    assert!(shapes_ber::Tree::decode_ber(&ber).is_err());
}

/// Open types in one another, as the additions of a type in itself are in
/// UPER, are written in a time of the square of their depth: each was
/// written twice, once to count its bits, and so 2 to the power of the
/// depth times in all.
#[test]
fn open_types_in_one_another_are_not_written_twice_each() {
    use wire::per::{self, BitSink};

    const DEPTH: usize = 20;

    fn write(w: &mut per::Writer<'_>, depth: usize, calls: &Cell<usize>) -> wire::Result<()> {
        calls.set(calls.get() + 1);

        if depth == 0 {
            w.bit(true);

            return Ok(());
        }

        w.open_type(|w| write(w, depth - 1, calls))
    }

    fn read(r: &mut per::Reader<'_>, depth: usize) -> wire::Result<bool> {
        if depth == 0 {
            return r.bit();
        }

        per::read_open_type(r, |r| read(r, depth - 1))
    }

    let calls = Cell::new(0);
    let mut counter = per::Writer::new(&mut []);

    write(&mut counter, DEPTH, &calls).unwrap();

    let Err(wire::Error::BufferTooSmall(length)) = counter.finish() else {
        panic!("An empty buffer is too small.");
    };

    assert_eq!(calls.get(), DEPTH + 1);
    calls.set(0);

    let mut out = vec![0; length];
    let mut w = per::Writer::new(&mut out);

    write(&mut w, DEPTH, &calls).unwrap();
    assert_eq!(w.finish().unwrap(), length);
    assert_eq!(calls.get(), 1 + DEPTH * (DEPTH + 3) / 2);
    // A byte of the length of each open type, and the byte of the bit.
    assert_eq!(length, DEPTH + 1);
    assert!(read(&mut per::Reader::new(&out, false), DEPTH).unwrap());
}

/// A value in an open type, as an addition of a type in itself is in
/// UPER, is as deep as the open type is, and not at the top again: data
/// nested deeper than 128 types that count, each in an open type, is an
/// error and not a stack overflow.
#[test]
fn deep_data_in_open_types_is_an_error_and_not_a_crash() {
    use wire::per::{self, BitSink};

    // What generated code reads of a type in itself, in an addition.
    fn read(r: &mut per::Reader<'_>) -> wire::Result<()> {
        r.enter()?;

        if r.bit()? {
            per::read_open_type(r, read)?;
        }

        r.leave();

        Ok(())
    }

    // A bit 0 at the bottom, and above it 5000 levels of a bit 1 and an
    // open type of the level below.
    let mut data = vec![0];

    for _ in 0..5000 {
        let mut out = vec![0; data.len() + 3];
        let mut w = per::Writer::new(&mut out);

        w.bit(true);
        w.open_type(|w| {
            w.bytes(&data);

            Ok(())
        })
        .unwrap();

        let length = w.finish().unwrap();

        out.truncate(length);
        data = out;
    }

    let error = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || read(&mut per::Reader::new(&data, false)).unwrap_err())
        .unwrap()
        .join()
        .unwrap();

    assert_eq!(error.to_string(), "The data is nested too deeply.");
}

#[test]
fn a_value_the_enumeration_does_not_know_is_an_error() {
    // A square of the color of the first addition, and of the second, which
    // it does not have: the index of the alternative of Shape (001), if
    // there is a color (1), the side less 1 (0000000), an addition (1),
    // which is small (0) and its index.
    assert_eq!(
        shapes_uper::Shape::decode_uper(&[0x30, 0x10, 0x00]).unwrap(),
        shapes_uper::Shape::Square(shapes_uper::ShapeSquare {
            side: 1,
            color: Some(shapes_uper::Color::Violet),
        })
    );
    assert!(shapes_uper::Shape::decode_uper(&[0x30, 0x10, 0x20]).is_err());
    assert_eq!(shapes_uper::Color::from_number(4), None);
}

#[test]
fn borrowed_values_borrow_the_data() {
    let data = &certificates()[0].1;
    let certificate = rfc5280::Certificate::decode_der(data).unwrap();
    let serial = certificate.tbs_certificate.serial_number;
    let signature = certificate.signature;

    // The bits of the signature are those of the data, not a copy.
    let bytes: Vec<u8> = signature.bytes().collect();
    let at = data
        .windows(bytes.len())
        .position(|window| window == bytes)
        .unwrap();

    assert!(at > 0);
    assert!(!serial.is_negative());
}

#[test]
fn only_the_selected_codec_is_generated() {
    let data = fs::read(root().join("../../examples/compiled/rfc5280.asni")).unwrap();
    for codec in [Encoding::Ber, Encoding::Der, Encoding::Uper] {
        let (text, _) = generate(
            &data,
            Options {
                codec,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(text.contains(&format!("pub fn encode_{}", codec.name())));
        for other in [Encoding::Ber, Encoding::Der, Encoding::Uper] {
            if other != codec {
                assert!(!text.contains(&format!("pub fn encode_{}", other.name())));
                assert!(!text.contains(&format!("pub fn decode_{}", other.name())));
                assert!(!text.contains(&format!("pub fn to_{}", other.name())));
            }
        }
        let absent = if codec == Encoding::Uper {
            "ber"
        } else {
            "uper"
        };
        assert!(!text.contains(&format!("fn {absent}_")));
        assert!(!text.contains("Asn1"));
        if codec != Encoding::Uper {
            assert!(!text.contains(" per::"));
            assert!(!text.contains("wire::per"));
            assert!(!text.contains("uper_index"));
        }
    }
}

#[test]
fn the_cli_selects_one_codec_and_rejects_unsupported_codecs() {
    let folder =
        std::env::temp_dir().join(format!("asnkit-codec-selection-{}", std::process::id()));
    let source = root().join("../../examples/compiled/foo.asni");
    for codec in [
        None,
        Some("ber"),
        Some("der"),
        Some("uper"),
        Some("oer"),
        Some("all"),
    ] {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_asnkit-gen-rust-codec"));
        command.arg("--asni").arg(&source).arg("--out").arg(&folder);
        if let Some(codec) = codec {
            command.arg("--opt").arg(format!("codec={codec}"));
        }
        let output = command.output().unwrap();
        if matches!(codec, Some("oer" | "all")) {
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("codec=ber|der|uper"));
        } else {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let text = fs::read_to_string(folder.join("foo.rs")).unwrap();
            let selected = codec.unwrap_or("ber");
            assert!(text.contains(&format!("pub fn encode_{selected}")));
            for other in ["ber", "der", "uper"] {
                if other != selected {
                    assert!(!text.contains(&format!("pub fn encode_{other}")));
                }
            }
        }
    }
    fs::remove_dir_all(folder).unwrap();
}

/// A BIT STRING with named bits is a type that knows them, of which a
/// device makes a value without allocating, as OTPS has its flags.
#[test]
fn named_bits_are_made_and_read_by_their_names_without_allocating() {
    use otps::CapsuleFlags;

    static FLAGS: [u8; CapsuleFlags::BYTES] =
        CapsuleFlags::bytes(&[CapsuleFlags::KEY_SET, CapsuleFlags::PATCH]);

    let mut out = [0; 8];
    let mut length = 0;
    let mut read = false;

    assert_eq!(
        allocations(|| {
            let flags = CapsuleFlags::from_bytes(&FLAGS);

            length = flags.encode_der(&mut out).unwrap();
            read = flags.key_set() && flags.patch() && !flags.compressed();
            read &= !flags.has_unknown_bits();
        }),
        0
    );
    assert!(read);
    // What asnkit-gen-rust encodes for the same flags.
    assert_eq!(out[..length], [0x03, 0x02, 0x05, 0x60]);
    assert_eq!(
        CapsuleFlags::decode_der(&out[..length]).unwrap(),
        CapsuleFlags::from_bytes(&FLAGS)
    );
    assert_eq!(
        encode(|out| CapsuleFlags::from_bytes(&CapsuleFlags::bytes(&[])).encode_der(out)),
        [0x03, 0x01, 0x00]
    );

    // Bit 5 has no name, nor have the bits between those that have one.
    let unknown = CapsuleFlags::decode_der(&[0x03, 0x02, 0x02, 0x44]).unwrap();

    assert!(unknown.key_set() && unknown.get(5) && unknown.has_unknown_bits());
    assert!(!shapes::Permissions::from_bytes(&[0x80, 0x40]).has_unknown_bits());
    assert!(shapes::Permissions::from_bytes(&[0x88, 0x40]).has_unknown_bits());
    assert_eq!(shapes::Permissions::BYTES, 2);
    assert!(shapes::Permissions::from_bytes(&[0x20]).set_2());
}

#[test]
fn named_numbers_are_constants() {
    assert_eq!(
        (
            otps::OneAsymmetricKey::VERSION_V1,
            otps::OneAsymmetricKey::VERSION_V2
        ),
        (0u8, 1u8)
    );
    // 1000 is not in the range of Level, nor in a u8.
    assert_eq!(shapes::level::HUGE, 1000i128);
    assert_eq!(rfc5280::version::V3, 2i128);
}

/// The types of tests/test_depth.py, of which data is as deep as the
/// runtime decodes or a level deeper, with an INTEGER for the REAL that
/// the plugin does not support, and a type of a list of INTEGERs and a
/// SET of itself.
const DEPTH: &str = "Depth DEFINITIONS AUTOMATIC TAGS ::= BEGIN
Json ::= CHOICE { number INTEGER, array SEQUENCE OF Json }
Node ::= SEQUENCE { next [5] EXPLICIT Node OPTIONAL, ..., more Node OPTIONAL }
Chain ::= SEQUENCE { next Chain OPTIONAL, items SEQUENCE OF INTEGER OPTIONAL }
Bag ::= SET { bag Bag OPTIONAL, ... }
Text ::= SEQUENCE { s OCTET STRING, ... }
Words ::= SET OF Text
END";

fn depth_asni() -> Vec<u8> {
    asnkit_compiler::compile_to_asni(&asnkit_compiler::Input::String(DEPTH.to_string())).unwrap()
}

/// A TLV of the tag `tag` and of a definite length.
fn tlv(tag: u8, contents: &[u8]) -> Vec<u8> {
    let length = contents.len();
    let mut out = vec![tag];

    match length {
        0..128 => out.push(length as u8),
        128..256 => out.extend([0x81, length as u8]),
        _ => out.extend([0x82, (length >> 8) as u8, length as u8]),
    }

    out.extend_from_slice(contents);
    out
}

/// A Text of which the string is in parts nested `count` deep, as
/// tests/test_depth.py has it.
fn ber_parts(count: usize) -> Vec<u8> {
    [
        &b"\x30\x80\xa0\x80"[..],
        &b"\x24\x80".repeat(count),
        b"\x04\x01x",
        &b"\x00\x00".repeat(count),
        b"\x00\x00\x00\x00",
    ]
    .concat()
}

/// A Text with an addition not known, of an indefinite length, nested
/// `count` deep in itself, as tests/test_depth.py has it.
fn ber_addition(count: usize) -> Vec<u8> {
    [
        &b"\x30\x80\x80\x01x\xbf\x1f\x80"[..],
        &b"\x30\x80".repeat(count),
        &b"\x00\x00".repeat(count),
        b"\x00\x00\x00\x00",
    ]
    .concat()
}

/// That the code decodes `data` as the type `name` where the runtime
/// does, as the runtime says it does, and encodes it again as the runtime
/// does, and else fails as data too deep: what it does not do is added to
/// `failures`.
fn as_the_runtime(
    runtime: &Specification,
    name: &str,
    data: &[u8],
    generated: wire::Result<Vec<u8>>,
    decodes: bool,
    case: &str,
    failures: &mut Vec<String>,
) {
    let case = format!("{name}, {case}");

    match (runtime.decode(name, data), generated) {
        (Ok(value), generated) => {
            assert!(decodes, "{case}: the runtime decodes it");

            match generated {
                Ok(bytes) if bytes == runtime.encode(name, &value).unwrap() => {}
                Ok(_) => failures.push(format!("{case}: encoded again otherwise")),
                Err(error) => failures.push(format!(
                    "{case}: the runtime decodes it, the code fails: {error}"
                )),
            }
        }
        (Err(error), generated) => {
            assert!(!decodes, "{case}: the runtime fails: {error}");
            assert!(
                error.to_string().contains("nested too deeply"),
                "{case}: {error}"
            );

            match generated {
                Err(error) if error.to_string() == "The data is nested too deeply." => {}
                Err(error) => failures.push(format!("{case}: the code fails otherwise: {error}")),
                Ok(_) => failures.push(format!("{case}: the runtime fails, the code decodes it")),
            }
        }
    }
}

/// Data as deep as the runtime decodes, or a level deeper, which the code
/// decodes, or refuses, as the runtime does: of explicit tags, additions,
/// CHOICEs, SEQUENCE OFs, a SET and strings in parts, made with the code,
/// which encodes a value however deep it is.
macro_rules! depth_tests {
    ($name:ident, $module:ident, $codec:ident, $encode:ident, $decode:ident, $into:ident) => {
        #[test]
        fn $name() {
            use $module::*;

            let runtime = Specification::from_asni(
                &depth_asni(),
                &Checks::default(),
                runtime::Options::new(Codec::$codec),
            )
            .unwrap();
            let codec = Codec::$codec;
            let mut failures = Vec::new();

            // Nodes in one another, the next or the addition more as
            // `more` tells of each, the deepest `count` below the top.
            let nodes = |count: usize, more: &dyn Fn(usize) -> bool| {
                let mut value = Node {
                    next: None,
                    more: None,
                };

                for index in 0..count {
                    let inner = Some(Box::new(value));

                    value = match more(index) {
                        true => Node {
                            next: None,
                            more: inner,
                        },
                        false => Node {
                            next: inner,
                            more: None,
                        },
                    };
                }

                value
            };

            for (count, decodes) in [(127, true), (128, true), (129, false)] {
                for (what, more) in [
                    ("next", &(|_| false) as &dyn Fn(usize) -> bool),
                    ("more", &|_| true),
                    ("every other more", &|index| index % 2 == 1),
                ] {
                    let data = nodes(count, more).$encode().unwrap();
                    let generated = Node::$decode(&data).and_then(|value| value.$encode());

                    as_the_runtime(
                        &runtime,
                        "Node",
                        &data,
                        generated,
                        decodes,
                        &format!("{count} {what}"),
                        &mut failures,
                    );
                }
            }

            // Arrays in one another around a number, or the deepest
            // empty: an array is a level below its CHOICE, and the CHOICE
            // of an item a level below the array.
            let json = |count: usize, number: bool| -> Json<'static> {
                let mut value = match number {
                    true => Json::Number(1),
                    false => Json::Array(wire::SequenceOf::new(&[])),
                };

                for _ in 0..count - usize::from(!number) {
                    let items: &'static [Json<'static>] = Box::leak(Box::new([value]));

                    value = Json::Array(wire::SequenceOf::new(items));
                }

                value
            };

            for (count, number, decodes) in [
                (63, true, true),
                (64, true, false),
                (64, false, true),
                (65, false, false),
            ] {
                let data = json(count, number).$encode().unwrap();
                let generated = Json::$decode(&data).and_then(|value| value.$encode());
                let case = format!(
                    "{count} arrays, {}",
                    if number { "a number" } else { "empty" }
                );

                as_the_runtime(
                    &runtime,
                    "Json",
                    &data,
                    generated,
                    decodes,
                    &case,
                    &mut failures,
                );
            }

            // Chains in one another, the deepest `count` below the top with
            // `items`: a list of INTEGERs a level below it, and each INTEGER
            // a level below the list.
            let chain = |count: usize, items: Option<&'static [i64]>| {
                let mut value = Chain {
                    next: None,
                    items: items.map(wire::SequenceOf::new),
                };

                for _ in 0..count {
                    value = Chain {
                        next: Some(Box::new(value)),
                        items: None,
                    };
                }

                value
            };

            for (count, items, decodes) in [
                (126, Some(&[1][..]), true),
                (127, Some(&[][..]), true),
                (127, Some(&[1][..]), false),
                (128, None, true),
                (128, Some(&[][..]), false),
            ] {
                let data = chain(count, items).$encode().unwrap();
                let generated = Chain::$decode(&data).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Chain",
                    &data,
                    generated,
                    decodes,
                    &format!("{count} {items:?}"),
                    &mut failures,
                );
            }

            for (count, decodes) in [(128, true), (129, false)] {
                let mut value = Bag { bag: None };

                for _ in 0..count {
                    value = Bag {
                        bag: Some(Box::new(value)),
                    };
                }

                let data = value.$encode().unwrap();
                let generated = Bag::$decode(&data).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Bag",
                    &data,
                    generated,
                    decodes,
                    &format!("{count}"),
                    &mut failures,
                );
            }

            if codec == Codec::Uper {
                // A Node with an addition it does not know, as deep as may
                // be, of which nothing is decoded: the runtime decodes it.
                use wire::per::{self, BitSink};

                for (count, decodes) in [(128, true), (129, false)] {
                    let mut out = vec![0; 64];
                    let mut w = per::Writer::new(&mut out);

                    for _ in 0..count {
                        // No addition, and the next.
                        w.bit(false);
                        w.bit(true);
                    }

                    // Additions, no next, and of two additions the second.
                    w.bit(true);
                    w.bit(false);
                    w.normally_small_length(2).unwrap();
                    w.bit(false);
                    w.bit(true);
                    w.align();
                    w.open_type(|w| {
                        w.bit(true);

                        Ok(())
                    })
                    .unwrap();

                    let length = w.finish().unwrap();
                    let data = &out[..length];
                    let generated = Node::$decode(data).and_then(|value| value.$encode());
                    let case = format!("{count} next, an addition not known");

                    as_the_runtime(
                        &runtime,
                        "Node",
                        data,
                        generated,
                        decodes,
                        &case,
                        &mut failures,
                    );
                }

                assert!(failures.is_empty(), "{}", failures.join("\n"));

                return;
            }

            // A Node and a Bag with an addition they do not know: the
            // runtime looks for the members of what has contents, which are
            // too deep a level below the deepest.
            let unknown = [0x89, 0x01, 0x00];

            for (count, decodes) in [(127, true), (128, false)] {
                let mut node = tlv(0x30, &unknown);
                let mut bag = unknown.to_vec();

                for _ in 0..count {
                    node = tlv(0x30, &tlv(0xa5, &node));
                    bag = tlv(0xa0, &bag);
                }

                let bag = tlv(0x31, &bag);
                let case = format!("{count}, an addition not known");
                let generated = Node::$decode(&node).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Node",
                    &node,
                    generated,
                    decodes,
                    &case,
                    &mut failures,
                );

                let generated = Bag::$decode(&bag).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Bag",
                    &bag,
                    generated,
                    decodes,
                    &case,
                    &mut failures,
                );
            }

            if codec == Codec::Der {
                assert!(failures.is_empty(), "{}", failures.join("\n"));

                return;
            }

            // Strings in parts and additions skipped, as in
            // tests/test_depth.py.
            for (count, decodes) in [(126, true), (127, true), (128, false)] {
                let data = ber_parts(count);
                let generated = Text::$decode(&data).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Text",
                    &data,
                    generated,
                    decodes,
                    &format!("{count} parts"),
                    &mut failures,
                );

                let data = ber_addition(count);
                let generated = Text::$decode(&data).and_then(|value| value.$encode());

                as_the_runtime(
                    &runtime,
                    "Text",
                    &data,
                    generated,
                    decodes,
                    &format!("{count} in an addition"),
                    &mut failures,
                );
            }

            for (count, decodes) in [(125, true), (126, true), (127, false)] {
                let data = [&b"\x31\x80"[..], &ber_parts(count), b"\x00\x00"].concat();
                let generated =
                    words::$decode(&data).map(|value| encode(|out| words::$into(&value, out)));

                as_the_runtime(
                    &runtime,
                    "Words",
                    &data,
                    generated,
                    decodes,
                    &format!("{count} parts"),
                    &mut failures,
                );
            }

            assert!(failures.is_empty(), "{}", failures.join("\n"));
        }
    };
}
depth_tests!(
    der_data_is_as_deep_as_the_runtime_decodes,
    depth,
    Der,
    to_der,
    decode_der,
    encode_der
);
depth_tests!(
    ber_data_is_as_deep_as_the_runtime_decodes,
    depth_ber,
    Ber,
    to_ber,
    decode_ber,
    encode_ber
);
depth_tests!(
    uper_data_is_as_deep_as_the_runtime_decodes,
    depth_uper,
    Uper,
    to_uper,
    decode_uper,
    encode_uper
);
