asnkitrt
========

Encodes and decodes ASN.1 using compiled specifications: ``.asni``
files produced by the `asnkitcc`_ compiler. It never parses ASN.1 and
has no dependencies.

.. code-block:: python

   >>> import asnkitrt
   >>> foo = asnkitrt.load_asni_file('foo.asni', 'uper')
   >>> encoded = foo.encode('Question', {'id': 1, 'question': 'Is 1+1=3?'})
   >>> foo.decode('Question', encoded)
   {'id': 1, 'question': 'Is 1+1=3?'}

The supported codecs are BER, DER, JER, OER, PER, UPER and XER, and
GSER for encoding only. Each is imported only when used. JER applies the
JER encoding instructions of the specification (X.697: ``UNWRAPPED``,
``OBJECT``, ``ARRAY``, ``NAME``, ``TEXT`` and ``BASE64``), of ``.asni``
3.0. A Rust runtime
with the same behavior, and WebAssembly and C runtimes built from it,
live in the same
`repository`_, which also documents the formats and the known
limitations.

Decoding is strict: data that is not what the codec writes for the
type is a ``DecodeError``, and DER reads only DER, JER no member of an
object that a ``SEQUENCE`` or a ``SET`` does not have, but those of a
type with an extension marker, and XER no such element of one, and no
attribute, namespace, comment, processing instruction, CDATA section or
XML declaration but that of XER, unless the specification is loaded
with ``lenient=True``. Every error of the package is an
``asnkitrt.Error``. The ``offset`` of a ``DecodeError`` is where in the
data the error is, in bits for PER and UPER and in bytes for the other
codecs; for JER and XER, in bytes of the UTF-8 of the text, as the
other runtimes have it, and ``str()`` of the error does not tell it.
What is not JSON or not XML is told in the words of the other runtimes
too, as ``The XML ends before the document element is closed.``, and so
are octets that are not the characters of a string in BER, DER, OER,
PER and UPER, as ``Question.question: The string is not UTF-8.``, at
the offset the other runtimes give.

Known limits:

- The decoders of JER and XER refuse a ``data-value-descriptor`` of a
  ``CHARACTER STRING``. The decoder of JER does not read the
  ``base10Value`` object of a ``REAL`` (X.697 23.4), which no runtime
  writes, as it holds a ``REAL`` as a float, and reads JSON integers of
  up to 4300 digits.
- Constraints are checked as they are written in a compiled
  specification, those visible to PER (X.691 10.3); a value outside the
  root of one with an extension marker is taken, of every type (X.680
  52.1), and nothing of an inner type constraint with one is checked.
- GSER is asnkit's own form, for debug output, and not the text of RFC
  3641: it is written as a value assignment, ``name Type ::= ...``, and
  a value of a ``CHOICE`` as ``identifier : value``, with the spaces RFC
  3641 3.12 does not have.
- BER takes a subidentifier of an ``OBJECT IDENTIFIER`` that starts with
  the octet ``80`` and an ``INTEGER`` not in the fewest octets, which
  X.690 8.19.2 and 8.3.2 do not allow; DER refuses them.
- PER, UPER and OER take octets after the encoding of a value, and leave
  them out.
- An arc of an ``OBJECT IDENTIFIER`` written with a leading zero in JER
  and XER, as ``1.2.03``, is taken, and kept as it is written, where the
  runtime for Rust takes it as ``1.2.3``.
- A value is encoded and decoded 128 levels deep at most, as in the
  runtimes for Rust and the JVM; one nested deeper is an error. The
  checker of types leaves a value nested too deeply to the encoder,
  which refuses it as its codec counts the levels. The runtime leaves
  the recursion limit of Python as it is. A value as deep as may be,
  or one nested deeper, takes up to 920 frames of Python below the
  call with BER and DER, where each level of a type in itself is an
  explicit tag around a ``SEQUENCE``, and up to 660 with the other
  codecs, for the types the tests try. The default limit of 1000 then
  leaves 80 frames to the caller. With less, the error is a
  ``RecursionError``, as the limit is too low, and not an error of the
  data or the value. A thread with a stack of 256 KiB is enough.

The runtime reads version 2 ``.asni`` files. Recompile version 1 files
from their ASN.1 sources. A file whose CRC-32 does not match is
corrupt, and is not loaded. On ``load``, ``load_asni`` and
``load_asni_file``, options after ``numeric_enums`` are keyword-only.
Signing, encryption, nonces, binding and their options have been
removed. The CRC-32 is not authentication; provide any required
cryptographic protection outside the runtime.

.. _asnkitcc: https://crates.io/crates/asnkitcc

.. _repository: https://github.com/boxtheta/asnkit

License
-------

MIT. The compiler, ``asnkitcc``, is Apache-2.0, and an application that
only uses ``asnkitrt`` does not depend on it.
