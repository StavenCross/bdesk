# Swing controls on Linux

Bdesk uses the standard Linux accessibility tree. If a Swing window opens
but `app controls` reports `accessibility_unavailable`, check whether the
application runtime exposes an AT-SPI bridge. Bdesk does not change JVM
preferences. A missing bridge requested at JVM startup can prevent the app
from opening.

## Test one application

For an application launched with a Java class path, obtain a compatible
Java ATK Wrapper JAR and its matching native library from your distribution.
Set the following paths to the actual files and directories on your system.
Use this command in a separate application launcher, keeping the original
launcher available. Preserve any existing library paths and JVM options.

```sh
java -Djavax.accessibility.assistive_technologies=org.GNOME.Accessibility.AtkWrapper \
  -Djava.library.path="/path/to/directory-containing-libatk-wrapper" \
  -cp "/path/to/application.jar:/path/to/java-atk-wrapper.jar" example.Main
```

For a desktop entry, put the command on one Exec line with absolute paths.
Use the selected desktop's normal `app launch` or `app find`, then
`app controls` with the observed app reference. Press a known button and
query again to verify the result. Restore the original launcher to undo.

A Swing fixture on JetBrains Runtime 25 with Java ATK Wrapper 0.44 exposed
a button and reflected its changed label after press. Custom IDE controls,
modular launches and executable JAR launchers need their own verification.
