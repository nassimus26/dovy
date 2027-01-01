# The Android shell under Robolectric

The shell's Java classes (`../java/cc/dovy/ui`) run here on the JVM under
[Robolectric](https://robolectric.org) 4.18.1 and Android 16's framework
(`org.robolectric:android-all:16-robolectric-13921718-2`), with no Android SDK:

```
gradle -p products/ui/shell-android/robolectric test
```

- `fake/cc/dovy/ui/DovyNative.java` takes the place of the shell's
  `DovyNative`, whose methods are the JNI glue's: it records each call and
  keeps a text field that answers the input method as the shell's does
  (`src/textinput.dovy`). Everything else is the shell's own source.
- `test/cc/dovy/ui/ShellTest.java` drives `DovyActivity` through its
  lifecycle (`ActivityController`): the library starts once and runs while
  the activity is visible, memory warnings reach it, a destroyed activity no
  longer hears accessibility, the keyboard follows the focus and comes back
  with the window focus. It also drives `DovyInputConnection` as an input
  method would: the `EditorInfo`, `commitText`'s caret, the text around the
  caret and capitals, deleting code points, select all, cut, copy and paste,
  and extracted-text monitoring.
- `androidx-test/` is a stand-in, written for these tests, for the 14
  classes of androidx.test's monitor that Robolectric calls when it starts an
  application and drives activities (registries, lifecycle monitors, the
  `Stage` enums). androidx.test is published on Google's Maven only, and
  every other dependency comes from Maven Central, by the address
  `repo1.maven.org`. Robolectric's native runtime
  (`nativeruntime-dist-compat`) is left out too, so the tests use the legacy
  graphics and SQLite modes.
- The Choreographer is paused, with a frame each 16 ms of the looper's clock:
  the shell's view posts a frame from each frame, which would keep
  Robolectric's idling from ending otherwise.

`tests/android.rs` (`the_android_shell_runs_under_robolectric`) runs it when
Gradle and the cached android-all jar are there.
