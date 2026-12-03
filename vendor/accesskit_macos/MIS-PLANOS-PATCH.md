# AccessKit macOS compatibility patch

Published accesskit_macos 0.26.3, retaining its Apache-2.0/MIT licenses.
Only src/subclass.rs and the integration tests are taken from upstream commit
451885c1850ec1800cea1d0660bf8ba62e0f410d (AccessKit/accesskit#835):
https://github.com/AccessKit/accesskit/pull/835

This backports the KVO/Touch Bar teardown fix without changing the egui 0.36
accessibility API or disabling VoiceOver. Native Objective-C code remains
upstream dependency code; no unsafe application code is added.
Remove this patch when the GUI stack uses a compatible fixed AccessKit release.
The upstream main-thread integration tests reproduce observed-view teardown.
