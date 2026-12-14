# macOS user notifications

Notifications go through Apple's `UserNotifications` framework (`UNUserNotificationCenter`), which lets only a signed app bundle ask for authorization and schedule notifications. A bare `cargo run` binary cannot.

## Running a build that can notify

```sh
./script/run
```

On macOS this bundles `ZapNG.app` under `target/debug/bundle/osx/`, signs it with your Apple Development certificate (ad hoc if you have none) and starts it.

To get the bundle a user installs, signed the same way:

```sh
./script/bundle --channel oss --selfsign --nouniversal --open
```

## Testing the authorization prompt

macOS asks once per app. To be asked again:

1. Delete every `ZapNG` app on the machine, the one in Applications included.
2. Check that `ZapNG` is gone from Notifications in System Settings.
3. Log out and back in.
4. Build and run the app again.

Instead of logging out, you can reset Notification Center's database:

1. Run `sudo lsof | grep usernoted | grep db2` to find the database's path.
2. Run `killall usernoted && killall NotificationCenter`.
3. Run `rm <path-to-notification-center-db>`.

## Debugging

- Notifications in System Settings shows whether `ZapNG` is registered and what it may do (alerts, sound).
- The Console app shows the framework's errors when the app logs none: filter by `NotificationCenter` or `usernoted`.
- Add `NSLog` calls to `notifications.m`.
- If nothing helps, delete every `ZapNG` app and restart the machine.
