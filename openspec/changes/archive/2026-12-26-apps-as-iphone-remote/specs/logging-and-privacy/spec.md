# Spec Delta

## ADDED Requirements

### Requirement: Debug of an app shows the image length only
`Debug` of `ratv_companion::App` SHALL show the bundle id, the name, the type and the genre, and
the length of the image in bytes, not the bytes of the image. This holds with and without the
feature `sensitive-logs`.

#### Scenario: Debug of an app with an image
- **WHEN** a caller formats an `App` with the bundle id `com.example.app`, the name `Example`, an image of 5000 bytes, type 2 and genre 17 with `{:?}`
- **THEN** the output is `App { bundle_id: "com.example.app", name: "Example", image_len: Some(5000), app_type: Some(2), genre: Some(17) }`

#### Scenario: Debug of an app without an image
- **WHEN** a caller formats an `App` of `apps` with `{:?}`
- **THEN** the output has `image_len: None`
