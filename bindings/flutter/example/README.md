# slipkit example

A Linux app that shows what the `slipkit` package does. It draws a receipt as
a PNG with `Slipkit.preview` and prints the same receipt over TCP with
`Slipkit.tcp`, against the bundled `TM-T88V` profile.

## Run

```sh
flutter run -d linux
```

The window shows the preview once the native library has drawn it. The address
field holds the printer's host and port, `127.0.0.1:9100` by default. Print
sends the receipt to that address and reports what the job did. A failed print
reports the error kind and how much of the job may have reached the printer.

## Test

```sh
flutter test
```

The widget test starts the app, waits for the preview and checks that the image
and the profile name appear.
