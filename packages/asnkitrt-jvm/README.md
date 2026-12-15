# asnkitrt (JVM)

The asnkit runtime for the JVM, written in Kotlin, for Kotlin, Java and
the other languages of the JVM. It loads the `.asni` files produced by
`asnkitcc` and uses them to encode and decode ASN.1. It contains no
parser, and needs Java 17 or later.

The codecs are BER, DER, JER and XER. JER applies the JER encoding
instructions of the specification (X.697: `UNWRAPPED`, `OBJECT`,
`ARRAY`, `NAME`, `TEXT` and `BASE64`), of `.asni` 3.0. It can also
check values against their constraints. The other codecs of the runtime for Rust (OER, PER,
UPER and GSER) are not done yet.

```kotlin
import org.boxtheta.asnkitrt.Codec
import org.boxtheta.asnkitrt.Options
import org.boxtheta.asnkitrt.Specification
import org.boxtheta.asnkitrt.Value
import java.io.File

val foo = Specification.load(File("foo.asni"), Options(Codec.DER))
val question = Value.Map("id" to Value.Integer(1), "question" to Value.Text("Is 1+1=3?"))
val encoded = foo.encode("Question", question)  // 30 0e 02 01 01 16 09 49 73 ...
val decoded = foo.decode("Question", encoded)

foo.checkConstraints("Question", decoded)
```

From Java:

```java
Specification foo = Specification.load(new File("foo.asni"), new Options(Codec.DER, false, false));
Value decoded = foo.decode("Question", encoded);
```

It is on Maven Central as `org.boxtheta:asnkitrt`, with the version of
the other packages of asnkit:

```kotlin
repositories {
    mavenCentral()
}

dependencies {
    implementation("org.boxtheta:asnkitrt:2.0.0")
}
```

With Maven:

```xml
<dependency>
    <groupId>org.boxtheta</groupId>
    <artifactId>asnkitrt</artifactId>
    <version>2.0.0</version>
</dependency>
```

It is published to GitHub Packages too, under the same name. GitHub
Packages gives a Maven package only to who has an account: a build
needs the name of a user of GitHub and a token of theirs that can
`read:packages`, here from the environment:

```kotlin
repositories {
    mavenCentral()
    maven {
        url = uri("https://maven.pkg.github.com/boxtheta/asnkit")
        credentials {
            username = System.getenv("GITHUB_ACTOR")
            password = System.getenv("GITHUB_TOKEN")
        }
    }
}
```

- **Values** are `Value`s, as in the runtimes for Python and Rust: a
  `Value.Map` for a `SEQUENCE`, a `Value.Choice` for a `CHOICE`, and so
  on. An `INTEGER` is a `Value.Integer` of a `BigInteger`, of any size. An
  `OBJECT IDENTIFIER` is a `Value.ObjectIdentifier`, made with
  `Value.ObjectIdentifier.parse("1.2.840.113549")`. Dates and times are
  those of `java.time`, held to the microsecond, with their offset from
  UTC in minutes, or none for a local time.
- **Corrupt files** do not load: the CRC-32 in the header of an `.asni`
  file is checked before any of it is parsed; see `Asni.readHeader`.
- **Untrusted input** fails with an `AsnkitException` and nothing else,
  in time and memory proportional to the input, with nesting limited:
  the CBOR of a file to 64 levels by default (`Checks`), and values to 128.
- **Decoding is strict**: data that is not what the codec writes for
  the type is a `DecodeException`. DER reads only DER, and BER and DER
  nothing after the members of a `SEQUENCE` or a `SET` but the
  additions after an extension marker, and JER no member of an object
  that a `SEQUENCE` or a `SET` does not have but those of a type with an
  extension marker, and XER no element of one either, and no
  attribute, namespace, comment, processing instruction, CDATA section
  or XML declaration but that of XER, unless `lenient` of `Options` is set. A `CHOICE` in JER is an object of one
  member and in XER one element, an object has each name once and a
  member is given once in XER, a `SEQUENCE` in XER has its members in
  order, text and elements are where XER has them, and a `REAL` is one
  a float holds, lenient or not.
- **Errors** tell where in the value they are: an `EncodeException`,
  a `DecodeException` or a `ConstraintsException` has a `location`, and
  its message is as `Question.question: Expected data of type str.`. A
  `DecodeException` tells where in the data it is too, as its `offset`,
  in bytes, also of the UTF-8 of JER and XER: the member or element that
  is wrong, or where JSON or XML that is not JSON or XML is found not to
  be, with the same message and offset as the runtimes for Rust and
  Python give, as `S: The XML ends before the document element is
  closed.` at the end of `<S><a>1</a`.
- **Indented**: `encodeIndented` writes JER and XER with spaces for each
  level, as the runtime for Python does.
- **Thread-safe**: a `Specification` does not change after it is loaded.

## Dependencies

[Jackson](https://github.com/FasterXML/jackson)
(`jackson-dataformat-cbor`, with `jackson-core`) reads the CBOR of the
`.asni` files; the JSON of JER is read by a parser of the runtime's own,
which tells where each value is. The reader checks each CBOR item
against what `docs/file_formats.md` allows, as Jackson takes more: no
indefinite lengths, no byte strings but those of bignums, no other
tags, no simple values but `false`, `true` and `null`, and only text as
the keys of maps.
[Woodstox](https://github.com/FasterXML/woodstox) (`woodstox-core`,
with `stax2-api`) reads the XML of XER, with no document type
declaration, and so no entity but the five of XML, nor any that is
fetched, and elements nested 128 levels at most. Kotlin's standard
library is the only other dependency.

## Building

It is a Gradle build of its own, with the wrapper:

```text
cd packages/asnkitrt-jvm
./gradlew build
```

The tests read the vectors and the examples of the repository, and so
run from a checkout of it.

## Limitations

Constraints are checked as they are written in a compiled specification,
those visible to PER (X.691 10.3); a value outside the root of one with an
extension marker is taken, of every type (X.680 52.1), and nothing of an
inner type constraint with one is checked.

The decoders of JER and XER refuse a `data-value-descriptor` of a
`CHARACTER STRING`. The decoder of JER does not read the `base10Value`
object of a `REAL` (X.697 23.4), which no runtime writes, as it holds a
`REAL` as a float, and reads JSON integers of up to 4300 digits.

Other known limits, each of which a decoder takes in and none of which
makes a wrong value of one that is right:

- BER takes a subidentifier of an `OBJECT IDENTIFIER` that starts with
  the octet `80` and an `INTEGER` not in the fewest octets, which X.690
  8.19.2 and 8.3.2 do not allow; DER refuses them.
- A value is encoded and decoded 128 levels deep at most, as in the
  runtimes for Rust and Python.

Not supported: `ANY` and open types in JER and XER, which need their type, and
the type `EMBEDDED PDV`. These return an error; none produces a wrong value.
The `SIZE` of a `CHARACTER STRING` counts the characters of its character
abstract syntax, which the runtime does not know, and is not checked.

It is held to the vectors in
[`tests/vectors`](https://github.com/boxtheta/asnkit/blob/trunk/tests/vectors)
of the runtime for Rust, the one of reference: all of those of BER, DER,
JER and XER, including constraint checks, give the same bytes and values.
`SpecificationTest` decodes and encodes again the X.509 certificates the
runtime for Rust checks against OpenSSL.

Licensed under the MIT License. See `LICENSE-RUNTIMES`.
