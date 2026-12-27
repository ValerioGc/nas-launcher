# Settings

The sections are mounted with `AppSections`, keeping their drafts when the panel changes.
`components/SettingsTabLayout.vue` provides the title, the container (`div`, `section` or `form`),
the loading and the error with a `retry` event. The default slot holds the controls of the tab; the
`footer` slot holds its actions. The events of the form are forwarded to the container.
`components/SettingsStatus.vue` centralises the waiting and error messages for the layout, the
network and the updates. It takes `loading` and `error`; `retryable` adds the retry button that
emits `retry`, leaving the loading of the data to the calling component. Waiting is a spinner
(`CommonSpinner`) and an error is a banner (`AlertBanner`), the same two everywhere.
Data, API calls and the state of the save stay in the individual tabs. General saves by itself
after each change.
`styles/_settings.scss` arranges the shared controls into groups and aligned fields, without
touching the other applications. The navigation stays visible; the content scrolls separately. On a
phone the tabs are laid out on two rows and the fields in one column.
`store.ts` keeps the general preferences the backend confirmed; the forms do not change the applied
theme before the save. `background.ts` builds the style from bounded values and local images, and
works out the inks of the desktop labels and of the clock from the background under each of them, so
that they stay readable. `glass.ts` turns the transparency level into the opacity of the windows. The
lowest one keeps every text of the theme at a contrast of 4.5 over the darkest and the lightest colour
of the background, so a new wallpaper needs its `extremes` in `background.ts`. The applications
receive it as `windowOpacity` in their context.

GET/PUT `/api/settings/general` and `/power`, the network on `/api/network`, updates on
`/api/system/updates` and `/api/launcher/updates`, the account on the routes of the gateway. The access
rules and the sign-in policy are edited in nas-security-center. Types in `types/`.

**What is real and what is not.** Theme, language, accent colour and background are applied by the
launcher itself. The network section reads, scans and joins for real. The power rules are executed
by the scheduler in the backend, and the updates are installed by root units. Each of them needs its
`NAS_*_MODE=real` switch. SSH is managed from nas-security-center.

The Reset tab (`RecoverySettingsTab.vue`, the last one) holds the export and import of the
configuration (`ConfigTransfer.vue`, `/api/system/config`), then two `SystemReset.vue`. One brings the
NAS back to the wizard (`/api/system/reset`), the other removes it from the machine
(`/api/system/removal`). `resetActions.ts` holds what changes between the two. All of them ask for the
account password.

The Updates tab shows `components/LauncherUpdates.vue` first, with the current and available
versions and its own GET/POST `/api/launcher/updates` for the launcher software. Underneath are the
system packages, with their own selection and API, in a table of bounded height whose rows scroll.
Both sections check from a refresh icon with its name as tooltip and show `checkedAt`, the time of
the last check kept by the backend in the `updates` section of the settings. The token line says in
words whether a repository token is configured, with what that means as tooltip. The last card,
`components/AutomaticCheck.vue`, turns on the check at the start of the NAS and the periodic one
(`/api/settings/update-check`).
