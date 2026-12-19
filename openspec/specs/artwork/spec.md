# artwork Specification

## Purpose

Lets a caller show the image of the item that plays: fetch it over MRP in a given size, build a
sized URL when the app gives one, and read the image that Companion sends in the now playing
value.

## Requirements

### Requirement: Fetch the image of the current item
`artwork(width, height)` SHALL ask the device for the image of the current item at about that
size and return it with its bytes, MIME type, width and height. A size of 0 SHALL let the device
keep the aspect ratio for that side. The call SHALL return `None` when the reply has no image or
an empty image. The image bytes share the buffer of the reply, so a caller that keeps the
`Artwork` also keeps that buffer. The protocol that `AppleTv::artwork` needs is in
`apple-tv-handle`.

#### Scenario: Image with one size
- **WHEN** a caller calls `artwork(300, 0)` and the device answers with a PNG image 300 pixels wide
- **THEN** the result has the image bytes, MIME type `image/png` and width 300

#### Scenario: Item without image
- **WHEN** the reply holds an item without image data
- **THEN** the result is `Ok(None)`

### Requirement: The MIME type is detected when the device does not send it
The MIME type of a fetched image SHALL be the one the device sends. Without it, the type SHALL be
detected from the first bytes: `image/jpeg`, `image/png` or `image/webp`, else `None`.

#### Scenario: JPEG without a type
- **WHEN** the image starts with the bytes `FF D8 FF` and the device sends no MIME type
- **THEN** `mime_type` is `image/jpeg`

### Requirement: The image request fails like any MRP request
The image request SHALL fail with the errors of any MRP request, as `connection-lifecycle` and
`error-model` give them.

#### Scenario: No answer in time
- **WHEN** the image request left the outbox and the device does not answer within the time limit
- **THEN** the call fails with `Error::NoAnswer`

### Requirement: No app plays
When the device answers with an error code, the call SHALL fail with that code. When no app
plays, the device can send `CouldNotFindNowPlayingClient`, which `Error::mrp_device_code` then
returns.

#### Scenario: Home Screen with no app
- **WHEN** the device answers the image request with the error code `CouldNotFindNowPlayingClient`
- **THEN** the call fails and `mrp_device_code()` is that code

### Requirement: Sized artwork URL
`artwork_url_sized(width, height)` SHALL fill the `{w}`, `{h}`, `{c}` and `{f}` parts of an HTTP
URL template in `artwork_id` with the size, `bb` and `jpg`. If one size is 0, the other size
SHALL be used for both. If both are 0, the size SHALL be 600 x 600, because the image server
refuses very large sizes. Without a template it SHALL return `artwork_url`.

#### Scenario: Both sizes 0
- **WHEN** `artwork_id` is a template URL with `{w}x{h}bb.jpg` and a caller asks for 0 x 0
- **THEN** the URL holds `600x600bb.jpg`

#### Scenario: One size
- **WHEN** `artwork_id` is a template URL and a caller asks for 400 x 0
- **THEN** the URL holds `400x400`

### Requirement: The artwork id changes with the image
`artwork_id` SHALL be set when the item says that it has artwork or has an artwork URL: the
artwork identifier of the item, else its content id, else its item id. It SHALL be `None` when
the item has no artwork. Right after connect, the device may not answer with an image yet, so a
caller should wait until `artwork_id` is set, and fetch the image again when it changes.

#### Scenario: Item without artwork
- **WHEN** the item metadata says that no artwork is available and has no URL
- **THEN** `artwork_id` is `None`

### Requirement: The type of the image in the now playing value
`artwork_mime_type` SHALL detect the type of `artwork_data` from its first bytes as `image/jpeg`,
`image/png` or `image/webp`, else `None`. `merged-now-playing` says when the merged value holds
the image that Companion sends.

#### Scenario: PNG from Companion
- **WHEN** `artwork_data` starts with the PNG signature
- **THEN** `artwork_mime_type()` is `image/png`
