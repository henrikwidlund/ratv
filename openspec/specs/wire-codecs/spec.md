# wire-codecs Specification

## Purpose

Reads and writes the wire formats of the Apple TV protocols: TLV8 for pairing, OPACK for
Companion, and binary property lists for AirPlay and keyed archives. Data from a device can be
wrong or made to cause harm, so every decoder bounds its work and returns an error instead of a
panic.

## Requirements

### Requirement: TLV8 splits long values into fragments
The TLV8 writer SHALL write a value of up to 255 bytes as one item (type, length, value). It SHALL
split a longer value into items of 255 bytes with the same type, followed by one item with the
rest, if any. An empty value SHALL be written as the type and the length 0.

#### Scenario: A 300-byte value
- **WHEN** a value of 300 bytes is written with type 0x03
- **THEN** the output holds an item of type 0x03 with 255 bytes, then an item of type 0x03 with 45 bytes

#### Scenario: An empty value
- **WHEN** an empty value is written with type 0x06
- **THEN** the output is the two bytes `06 00`

### Requirement: TLV8 joins fragments when it decodes
The TLV8 decoder SHALL keep the items in their order and SHALL join an item to the item before it
when that item has the same type and a length of exactly 255 bytes. An item of another type
between two items of the same type SHALL keep them apart. Lookup by type SHALL return the first
value of that type, and the byte lookup SHALL return the first byte of that value.

#### Scenario: Fragments are joined
- **WHEN** the input holds an item of type 0x03 with 255 bytes and then one of type 0x03 with 45 bytes
- **THEN** the decoded message has one item of type 0x03 with 300 bytes

#### Scenario: A separator keeps two values apart
- **WHEN** two values of type 0x01, the first with 255 bytes, have an item of type 0xFF between them
- **THEN** the decoded message has two items of type 0x01

### Requirement: TLV8 has no end mark for a value
The TLV8 decoder SHALL read a value whose length is a multiple of 255 bytes (not 0), followed by
an item of the same type, as one value. A writer should put an item of another type, such as the
separator `0xFF`, between two such values.

#### Scenario: Two values of 255 bytes in a row
- **WHEN** two values of type 0x01 with 255 bytes each are written one after the other
- **THEN** the decoded message has one item of type 0x01 with 510 bytes

### Requirement: TLV8 refuses a cut-off item
The TLV8 decoder SHALL fail with the truncated error of `error-model` when an item header or its
value goes past the end of the input.

#### Scenario: Value shorter than its length
- **WHEN** the input is `06 05 01`
- **THEN** decode fails with the truncated error for offset 0

### Requirement: OPACK integers keep their value for signed readers
The OPACK encoder SHALL write integers from 0 to 0x27 as one tag byte and other integers that are
not negative with the fewest bytes (1, 2, 4 or 8) in which the top bit of the last byte stays 0. So
the values 0x80 to 0xFF SHALL use two bytes, because tvOS reads a one-byte integer as signed.
Negative integers SHALL keep their 64-bit pattern.

#### Scenario: A value of 200
- **WHEN** the integer 200 is encoded
- **THEN** the output is `31 C8 00`

#### Scenario: A small value
- **WHEN** the integer 5 is encoded
- **THEN** the output is the single byte `0D`

### Requirement: OPACK reads integers as the sender wrote them
The OPACK decoder SHALL read integers of 1, 2 and 4 bytes as unsigned and integers of 8 bytes with
their 64-bit pattern. It SHALL accept a 16-byte integer only when its high 8 bytes are zero, and
fail with an integer overflow error otherwise.

#### Scenario: A one-byte integer with the top bit set
- **WHEN** the input is `30 FF`
- **THEN** the decoded value is the integer 255

#### Scenario: A 16-byte integer that does not fit
- **WHEN** a 16-byte integer has a byte that is not zero in its high 8 bytes
- **THEN** decode fails with the integer overflow error

### Requirement: OPACK references resolve to earlier values
The OPACK encoder SHALL write a repeated value that is longer than one byte (a string, data, an
integer, a float, a date or a UUID) as a reference to its first copy, and the decoder SHALL resolve
a reference to the same value. The encoder and the decoder SHALL track the same values, so a
reference has the same index on both sides. A reference past the table of known values SHALL fail
with an invalid reference error that names the index.

#### Scenario: A repeated string
- **WHEN** an array with the strings "a" and "a" is encoded
- **THEN** the output is `D2 41 61 A0`, and decoding it gives the array with "a" two times

#### Scenario: A reference past the table
- **WHEN** the input is a reference with index 5 and no value was read before it
- **THEN** decode fails with the invalid reference error for index 5

### Requirement: An OPACK string is checked one time
The OPACK decoder SHALL check a string for valid UTF-8 when it reads it the first time, and a
reference to that string SHALL return the checked text without a second check. So the decode work
for shared strings SHALL grow with the input size, not with the number of references.

#### Scenario: Many references to one long string
- **WHEN** a message holds one long string and many references to it
- **THEN** every reference decodes to the same text and the text is checked one time

### Requirement: OPACK decode errors
The OPACK decoder SHALL fail with a typed error, never a panic, for input that is not one valid
value; the errors are in `error-model`. It SHALL refuse containers nested deeper than 32 levels and
bytes left after the top-level value. A prefix decode SHALL return the value and the bytes after it.

#### Scenario: Bytes after the value
- **WHEN** the input is `08 08`
- **THEN** decode fails with the trailing bytes error for 1 byte, and a prefix decode returns the value 0 and one byte

#### Scenario: Deep nesting
- **WHEN** the input has arrays nested 33 levels deep
- **THEN** decode fails with the too deep error

### Requirement: The OPACK encoder catches a wrong container count
A debug build of the OPACK encoder SHALL panic when the code that writes a container writes another
number of values than the count it gave.

#### Scenario: A dictionary with a missing value
- **WHEN** a debug build writes a dictionary of one entry and the code writes only the key
- **THEN** the encoder panics

### Requirement: Sized integers have a fixed width
The OPACK encoder SHALL write a sized integer with a width of 1, 2, 4 or 8 bytes. A request for any
other width SHALL panic in every build. A sized integer SHALL hold only the low bytes of the value
that fit in its width; the higher bytes are dropped.

#### Scenario: A width of 3 bytes
- **WHEN** the encoder is asked for a sized integer with a width of 3 bytes
- **THEN** it panics

#### Scenario: A value too large for the width
- **WHEN** the encoder writes the value `0x1234` as a sized integer of 1 byte
- **THEN** the integer holds only the byte `0x34`

### Requirement: Binary plist decode checks the layout
The binary plist decoder SHALL accept only input that starts with `bplist0` and has a valid 32-byte
trailer, with an offset table between the header and the trailer. Offsets, lengths and references
SHALL stay inside the objects, and dictionary keys SHALL be strings. Other input SHALL fail with a
typed error; the errors are in `error-model`.

#### Scenario: A plist that is cut short
- **WHEN** the last byte of a valid plist is removed
- **THEN** decode fails with the invalid trailer error

#### Scenario: A key that is not a string
- **WHEN** a dictionary uses an integer as its key
- **THEN** decode fails with the invalid key error

### Requirement: Binary plist integers
The binary plist decoder SHALL read integers of 1, 2 and 4 bytes as unsigned and of 8 bytes as
signed. It SHALL accept a 16-byte integer only when it fits in a signed 64-bit integer, and fail
with an integer overflow error otherwise.

#### Scenario: A 16-byte integer that is too large
- **WHEN** a 16-byte integer has a high part that is not zero and is not a sign extension
- **THEN** decode fails with the integer overflow error

### Requirement: Binary plist decode work is bounded
One binary plist decode SHALL read at most 100 000 values, counting each dictionary key and a shared
object each time it is referenced, and SHALL nest containers at most 32 levels deep. It SHALL fail
with the too many values error or the too deep error past these limits. The capacity it reserves for
containers before their items are read SHALL also be limited to 100 000 items in total.

#### Scenario: One array referenced many times
- **WHEN** a plist references the same array so often that more than 100 000 values would be read
- **THEN** decode fails with the too many values error

### Requirement: Binary plist string bytes are bounded
One binary plist decode SHALL read at most 16 string bytes for each input byte, and at least 64 KiB,
counting a shared string each time it is referenced. Past this limit it SHALL fail with the too many
string bytes error.

#### Scenario: A long string referenced many times
- **WHEN** a small plist references one long string so often that the string bytes pass 16 times the input size and 64 KiB
- **THEN** decode fails with the too many string bytes error

#### Scenario: Shared dictionary keys in a small plist
- **WHEN** a plist of 1 KiB has shared keys whose string bytes, counted for each reference, stay below 64 KiB
- **THEN** decode succeeds

### Requirement: Keyed archive references read UID 0 as not set
The keyed archive helper SHALL return no value for UID 0, which keyed archives use for `$null`,
and for a UID outside the object list. It SHALL return the object at the index for any other UID,
and SHALL return a value that is not a UID as it is.

#### Scenario: UID 0
- **WHEN** a field holds UID 0
- **THEN** the helper returns no value, so the field reads as not set

#### Scenario: UID past the object list
- **WHEN** a field holds a UID larger than the object list
- **THEN** the helper returns no value

### Requirement: Decoded values encode back to the same value
The OPACK and binary plist encoders SHALL write any value of their value type that is inside the
decode limits (nesting of at most 32 levels, and at most 100 000 values for a binary plist,
dictionary keys counted) so that the decoder returns an equal value. A NaN float or date is the one
exception. Strings and data from the input SHALL be borrowed from it where the format allows, and a
decoded value SHALL be convertible to one that owns all its data.

#### Scenario: Round trip
- **WHEN** any OPACK or plist value inside the decode limits and with no NaN float or date is encoded and the result is decoded
- **THEN** the decoded value equals the first value

#### Scenario: A value past the decode limits
- **WHEN** an OPACK value with arrays nested 33 levels deep is encoded and the result is decoded
- **THEN** decode fails with the too deep error

### Requirement: Decoders allocate little
The decoders SHALL borrow strings and data from the input. They SHALL allocate only for
containers, for UTF-16 strings in plists, for the TLV8 item list and joined TLV8 fragments, and
for an OPACK object table of more than 16 values. From 32 values in its table, the OPACK decoder
SHALL look up values in a hash set. Tests count these allocations. The reason is in ADR 0037.

#### Scenario: An OPACK string
- **WHEN** an OPACK message that holds only a string is decoded
- **THEN** the decode makes no allocation

#### Scenario: TLV8 without fragments
- **WHEN** a TLV8 message with no value longer than 255 bytes is decoded
- **THEN** the decode allocates only the item list

### Requirement: Encoders allocate little
When the output buffer has enough capacity, the TLV8 writer SHALL NOT allocate and the binary
plist encoder SHALL allocate only its offset table. In that case the OPACK encoder SHALL NOT
allocate when the message has at most 16 distinct values longer than one byte. Past 16 such values,
its table of written values SHALL allocate. Tests count the allocations of the TLV8 writer, of the
plist encoder and of the OPACK encoder with few values.

#### Scenario: An OPACK message into a used buffer
- **WHEN** an OPACK message with at most 16 distinct values longer than one byte is encoded into a buffer that already has enough capacity
- **THEN** the encode makes no allocation

#### Scenario: An OPACK message with many distinct values
- **WHEN** an OPACK message with 17 distinct strings that are not empty is encoded
- **THEN** the table of written values allocates

### Requirement: Decoded values have typed accessors
OPACK and binary plist values SHALL offer accessors that return a value only for the matching type.
A dictionary lookup by key SHALL return the value of the first entry with that string key. The float
accessor SHALL also convert integers. The OPACK unsigned accessor SHALL return the 64-bit pattern of
any integer, while the plist unsigned accessor SHALL return no value for a negative integer.

#### Scenario: A negative integer read as unsigned
- **WHEN** the integer -1 is read with the unsigned accessor
- **THEN** OPACK gives `u64::MAX` and the plist value gives no value

### Requirement: Decoded dictionaries keep their entries
An OPACK dictionary SHALL keep its entries in order, with duplicate keys as they are. A plist
dictionary SHALL keep the plist order. Dates in both formats are seconds since 2001-01-01 UTC.

#### Scenario: A dictionary with the same key twice
- **WHEN** an OPACK dictionary holds the key "a" two times and is looked up by "a"
- **THEN** the lookup gives the value of the first entry

### Requirement: No input makes a decoder panic
The TLV8, OPACK and binary plist decoders SHALL return a value or an error for every input. No
input SHALL make them panic, loop without end or use memory that is not bounded by the limits of
this capability and the input size.

#### Scenario: Random bytes
- **WHEN** any byte string is given to a decoder
- **THEN** the decoder returns a value or an error

### Requirement: The OPACK encoder looks up written values by hash
From 32 values in its table of written values, the OPACK encoder SHALL look up a value by hash, as
the decoder does. Below 32 values, it SHALL search the table in order. Each value in the table
that is written again SHALL become a reference to its first entry in both cases.

#### Scenario: Strings written again past 32 values
- **WHEN** an OPACK array of 40 distinct strings, followed by the strings 0, 15, 16, 31, 32 and 39 again, is encoded
- **THEN** each string written again is a reference to its first entry

### Requirement: Apple time converts to and from a system time
`ratv_codec::time::cocoa_time` SHALL convert a `SystemTime` to Apple time: seconds since 2001-01-01
UTC, negative before. `ratv_codec::time::system_time` SHALL convert Apple time to a `SystemTime`,
and return no value when the number is not finite or the time is outside the range of
`SystemTime`. `ratv_mrp` and `ratv::mrp` SHALL give both functions under the same names.

#### Scenario: The start of Apple time
- **WHEN** `system_time` is called with 0
- **THEN** it returns 2001-01-01 00:00:00 UTC, which is 978307200 s after the Unix epoch

#### Scenario: A time before 2001
- **WHEN** `system_time` is called with -5.5
- **THEN** it returns the time 5.5 s before 2001-01-01 00:00:00 UTC

#### Scenario: There and back
- **WHEN** a `SystemTime` of whole seconds is converted with `cocoa_time` and the result with `system_time`
- **THEN** the result is the same `SystemTime`

#### Scenario: Not a number or out of range
- **WHEN** `system_time` is called with NaN, an infinite value, or 1e19
- **THEN** it returns no value

### Requirement: The OPACK encoder writes floats of both sizes
The OPACK encoder SHALL write a 64-bit float with tag `0x36` and 8 bytes, and a 32-bit float
with tag `0x35` and 4 bytes, both little endian. The decoder SHALL read both as the same float
type.

#### Scenario: A 32-bit float
- **WHEN** the value 0.25 is written as a 32-bit float
- **THEN** the output is the byte `0x35` and 4 bytes, and it decodes to the float 0.25
