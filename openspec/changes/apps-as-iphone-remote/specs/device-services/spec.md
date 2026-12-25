# Spec Delta

## MODIFIED Requirements

### Requirement: Launch an app or open a URL
`launch_app(bundle_id)` SHALL send the request `LaunchApp` with the bundle id in `BundleIDKey`;
what it does when the device has no handler is in "Launch falls back to the legacy request".
The bundle id SHALL be sent as given, also when it is empty. `open_url(url)` SHALL send
`_launchApp` with the URL in `_urlS`; the device opens it in the app that handles it. Both SHALL
wait for the answer of the device.

#### Scenario: Launch by bundle id
- **WHEN** the caller calls `launch_app("com.netflix.Netflix")`
- **THEN** the device gets `LaunchApp` with `BundleIDKey` set to `com.netflix.Netflix`, and no `_launchApp`

#### Scenario: Open a URL
- **WHEN** the caller calls `open_url("https://example.com")`
- **THEN** the device gets `_launchApp` with `_urlS` set to `https://example.com`, and no `LaunchApp`

## ADDED Requirements

### Requirement: A launch of an unknown app gives no error
`launch_app` SHALL return `Ok` when the device answers `LaunchApp` without an error. A device
with tvOS 27.3 answers so also for a bundle id of no installed app, and then opens nothing. So
`Ok` SHALL mean only that the device took the request, not that an app opened.

#### Scenario: A bundle id of no installed app
- **WHEN** the caller calls `launch_app` with a bundle id that the device does not have, and the device answers `LaunchApp` with an empty dictionary
- **THEN** `launch_app` returns `Ok`

### Requirement: Launch falls back to the legacy request
When the device answers `LaunchApp` with the missing handler error (`_ec` 58822), `launch_app`
SHALL send `_launchApp` with the bundle id in `_bundleID` and return the result of that request,
and later `launch_app` calls on the connection SHALL send only `_launchApp`. When `LaunchApp`
fails in any other way, `launch_app` SHALL fail with that error and SHALL NOT send `_launchApp`.

#### Scenario: A device that does not know LaunchApp
- **WHEN** the device answers `LaunchApp` with `_ec` 58822 and the caller calls `launch_app` two times
- **THEN** the device gets `LaunchApp` and `_launchApp` for the first call and only `_launchApp` for the second, and both calls return `Ok`

#### Scenario: The legacy request is refused
- **WHEN** the device answers `LaunchApp` with `_ec` 58822 and `_launchApp` with `_ec` 4 and `_ed` "FBSOpenApplicationServiceErrorDomain", as tvOS 27.3 answers an unknown app
- **THEN** `launch_app` fails with a device error with code 4 and the domain "FBSOpenApplicationServiceErrorDomain"

#### Scenario: Another error to LaunchApp
- **WHEN** the device answers `LaunchApp` with `_ec` -6727 and the caller calls `launch_app` two times
- **THEN** both calls fail with a device error with code -6727, and the device gets `LaunchApp` two times and no `_launchApp`

#### Scenario: No answer to LaunchApp
- **WHEN** the device does not answer `LaunchApp`
- **THEN** the call fails with `Error::NoAnswer` and no `_launchApp` is sent

### Requirement: Read one app with its details
`app_details(index)` SHALL send one `FetchLaunchableApplicationsEvent` request with
`IncludeAppMetadataKey` true, `AppRangeStartingIndexKey` set to the index as decimal text,
`AppRangeCountKey` "1" and `UsePNG` true. It SHALL return an `AppDetails` with the app of the
one entry of `AppInfos` (the key of the entry is the bundle id, `LocalizedAppName` is the name)
and with `total`, the number in `AppCountKey`. It SHALL send no other request, also when the
request fails.

#### Scenario: The first app
- **WHEN** the caller calls `app_details(0)` and the device answers with one entry `com.example.app` with `LocalizedAppName` "Example", and `AppCountKey` 27
- **THEN** the device got `AppRangeStartingIndexKey` "0" and `AppRangeCountKey` "1", and the result has the app `com.example.app` with the name "Example" and `total` 27

#### Scenario: The largest index
- **WHEN** the caller calls `app_details(4294967295)`
- **THEN** the device gets `AppRangeStartingIndexKey` "4294967295"

#### Scenario: The device refuses the request
- **WHEN** the device answers the request with an error
- **THEN** `app_details` fails with that device error, and the device got one request

### Requirement: An index past the end gives no app
When `AppInfos` of the answer is empty, `app_details` SHALL return an `AppDetails` with `app`
`None` and with the `total` of the answer. This is not an error: a device with tvOS 27.3
answers so for the index that equals its number of apps and for a start index far above it.

#### Scenario: Index past the end
- **WHEN** the device has 27 apps and the caller calls `app_details(27)`
- **THEN** the result has `app` `None` and `total` 27

### Requirement: An app carries its image, type and genre
The `App` of `app_details` SHALL have `image` with the bytes of `ImageKey` as the device sent
them, `app_type` with the number of `ApplicationTypeKey` and `genre` with the number of
`ApplicationGenreKey`. A field SHALL be `None` when the entry lacks its key, when the value has
another type, or when the image has no bytes. The library SHALL NOT check or convert the image.
Each `App` of `apps` SHALL have `None` in all three. `App` SHALL be non-exhaustive.

#### Scenario: An entry with all fields
- **WHEN** the entry has an `ImageKey` of 5000 bytes, `ApplicationTypeKey` 2 and `ApplicationGenreKey` 17
- **THEN** the app has an `image` of these 5000 bytes, `app_type` `Some(2)` and `genre` `Some(17)`

#### Scenario: An entry with only a name
- **WHEN** the entry has `LocalizedAppName` and no other key
- **THEN** the app has `None` in `image`, `app_type` and `genre`

#### Scenario: An image without bytes
- **WHEN** the entry has an `ImageKey` with no bytes
- **THEN** the app has `image` `None`

#### Scenario: An app from apps
- **WHEN** the caller calls `apps`
- **THEN** each `App` has `None` in `image`, `app_type` and `genre`

### Requirement: An app answer that cannot be read fails the call
`app_details` SHALL fail with a Companion error for a missing or wrong field when the answer
has no content dictionary, when `AppInfos` is missing or is not a dictionary, when `AppInfos`
has more than one entry, when the key of the entry is not text, when the entry is not a
dictionary or has no text in `LocalizedAppName`, or when `AppCountKey` is missing or is not an
integer from 0 to 4 294 967 295. The connection SHALL stay open.

#### Scenario: An answer in the form of apps
- **WHEN** the device answers with a dictionary of bundle id to name and no `AppInfos`
- **THEN** `app_details` fails with a Companion error that names `AppInfos`, and a later request on the connection works

#### Scenario: Two entries
- **WHEN** the device answers with two entries in `AppInfos`
- **THEN** `app_details` fails with a Companion error that names `AppInfos`

#### Scenario: An entry without a name
- **WHEN** the one entry has no `LocalizedAppName`
- **THEN** `app_details` fails with a Companion error that names `LocalizedAppName`

#### Scenario: A negative count
- **WHEN** the answer has `AppCountKey` -1
- **THEN** `app_details` fails with a Companion error that names `AppCountKey`

### Requirement: An app answer above the frame limit closes the connection
An answer to `app_details` that is larger than the largest Companion frame that the library
accepts (1 MiB) SHALL close the connection, as any frame above that limit. `app_details` SHALL
then fail with `Error::Disconnected`, and `closed` SHALL give the frame too large error.

#### Scenario: An image of 2 MiB
- **WHEN** the device answers `app_details(0)` with an image of 2 MiB
- **THEN** `app_details` fails with `Error::Disconnected`, and `closed` gives an error where `is_too_large` is true
