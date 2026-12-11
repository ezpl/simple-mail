# Simple Mail

This repository, [ezpl/simple-mail](https://github.com/ezpl/simple-mail), is a further development of
[Simple Mail by Cortexist](https://github.com/cortexist/simple-mail), maintained separately. It is not the original
and is not published by Cortexist.

A desktop client for mail, calendar, contacts and tasks, built with Tauri 2, Svelte 5 and Rust. Releases are for Windows only, as an NSIS setup.

## Conversations as chat

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/conversation-light.png">
  <img alt="A conversation as message cards with the sent reply on the right, and a reply with a list and a JSON code block in the reply box underneath" src="./screenshots/conversation.png">
</picture>

- Messages show as cards, oldest or newest first; sent messages sit on the right.
- Quoted text and signatures fold behind **Show quoted text** and **Show signature**; signatures are learned per
  sender.
- The reply box under the conversation takes formatted text, lists, pasted images and dropped files.
- Code blocks are coloured by language and tidied with **Format** (JSON, HTML, CSS, JavaScript, TypeScript).
- **Chat view** switches to the classic view; the expand button moves the reply to the full editor.

## AI sorts the mail

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/ai-sorting-light.png">
  <img alt="A phishing message in Junk, with its AI scores and an authentication warning" src="./screenshots/ai-sorting.png">
</picture>

- New Inbox mail is scored for spam, phishing and need of attention; the scores show on each message.
- Spam or phishing at 0.85 or above goes to Junk; attention at 0.7 or above marks it Priority. A manual choice is
  kept.
- A failed SPF, DKIM or DMARC check shows an authentication warning.
- AI is off by default; set-up is under [AI](#ai).

## Mail

### Accounts
- IMAP and SMTP, any number of accounts.
- Server settings are found from the address, MX record included, and the login is tested before saving.
- **Sign in with Google** covers IMAP, SMTP, CalDAV and CardDAV; it needs a client ID and secret in
  `~/.simple-mail/google-oauth-client.json`. Without it, Gmail takes an app password.

### Message list

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/message-list-light.png">
  <img alt="Priority and Regular tabs over conversations, one expanded with each reply on its own row" src="./screenshots/message-list.png">
</picture>

- **Priority** and **Regular** split the inbox; a filter shows all, starred or unread.
- Conversations expand in the list; the chips count received and sent messages.
- Flags, reminders and attachments show on each row; sender colours follow the domain.
- Checkboxes or Ctrl+A select several messages; dragging onto a folder moves them.

### Folders

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/folders-light.png">
  <img alt="The folder pane with pinned and coloured folders" src="./screenshots/folders.png">
</picture>

- The folder menu has **New folder**, **Rename**, **Move to**, **Pin**, **Colour**, **Empty folder** and **Mark all
  read**; changes reach the server.
- **Standard folders** chooses, per account, the Sent, Drafts, Deleted Items, Junk and Archive folders.

### Reading
- Attachments open in **Preview**; blocked file types, an editable list, are only saved.
- Remote images wait for **Load images**, or always load for a chosen sender or domain; never in Junk.
- **Unsubscribe** uses the mailing list's own address.
- Messages, `.eml` files and `mailto:` links open in their own window; the app registers as a Windows mail client.

### Sending
- **Delayed send** holds mail in the Outbox for 5 to 30 seconds, with **Send now** and **Cancel sending**; failed
  sends are retried.
- A star can carry a **Remind me** time; a due reminder offers **Done** and **Postpone**.
- New Inbox mail arrives within a second through IMAP IDLE.

### Search

| Operator | Matches |
|----------|---------|
| `from:` `to:` `subject:` | Sender, any recipient, subject |
| `label:` | Gmail label, exact; quote names with spaces |
| `is:` | `read`, `unread`, `starred`, `replied`, `pinned`, `priority`, `regular` |
| `has:attachment` | Messages with an attachment |
| `re:` | JavaScript regular expression over subject, sender and body |

- Bare words match subject, sender and downloaded bodies; clauses combine with AND.
- **Download all messages** (needs a **Storage limit**) keeps every body on the PC, so search covers all mail.

### Keyboard shortcuts

| Keys | Action |
|------|--------|
| Ctrl+1 to Ctrl+4 | Mail, Calendar, Contacts, Tasks |
| Ctrl+Enter | Send; during the send delay, send at once |
| Delete / Shift+Delete | Delete / delete for good |
| Insert | Star or unstar |
| Ctrl+A | Select every message in the list |
| Ctrl+Shift+M | Move the selection, or the folder in focus |
| Ctrl+Shift+N | New subfolder under the folder in focus |
| F2 | Rename the folder in focus |
| Ctrl+Shift+P | Pin or unpin the folder in focus |
| Ctrl+K | Insert link in the editor |
| Shift+Alt+F | Format the code block |
| Ctrl with +, -, wheel, 0 | Message text size |
| Ctrl+Shift with +, -, wheel, 0 | Whole window size |

## Calendar, contacts and tasks

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/calendar-light.png">
  <img alt="Week view with events in calendar colours, all-day events and the current time" src="./screenshots/calendar.png">
</picture>

- **Calendar** syncs over CalDAV: Day, Week and Month views, recurring and all-day events, alerts, attendees and
  online meetings.
- **Invitations** arrive as cards with **Accept**, **Tentative** and **Decline**; the answer is emailed to the
  organiser. iCalendar files are imported.
- **Contacts** sync over CardDAV, with favourites, lists, muting and **Meet**.
- **Tasks** shows CalDAV task lists with due dates, priority and repeats, and can show them in the calendar.
- One **Server login** finds both calendar and contacts; **Local Sync Server** shares them on the network.

## Settings sync
- **Sync across PCs** carries settings and accounts in a profile encrypted with a passphrase typed on each PC.
- The profile sits in a hidden IMAP folder on a chosen account, or in an exported file.
- Mail, events and contacts come from the servers, not the profile.
- AI verdicts from the last 30 days and agent key hashes travel too; the **Sync across PCs** page lists what stays
  per PC.

## AI

Off by default. The **AI** tab takes two optional model APIs; each feature also needs its switch on the account.

- **Language model**: an OpenAI-compatible API; a local server needs no key. It writes **AI Draft** replies with
  earlier related mail as context, and makes the decisions when no decision model is set.
- **Decision model**: TypeSafe System One (Jev, `https://api.typesafe.ai/v1`, `jev-latest`). With a key stored it
  makes every decision from yes/no probabilities; it writes no drafts.
- Per account: **Junk Filtering**, **Priority Detection**, **No-reply Detection** (Reply is disabled when the reply
  address is judged unmonitored) and **External Agent Access**.
- **Agent API (MCP)** listens on loopback only (default `127.0.0.1:8765`). Agents use an app key from
  **Generate Key**, stored as a hash; its tools search, read, send, move and delete mail, write drafts and classify.
- Subjects, bodies, addresses and headers go to the configured endpoints; a local endpoint keeps them on the PC.

## Credential storage
- Passwords and API keys are encrypted with AES-256-GCM; the key sits in the OS credential store. On Linux this
  needs a Secret Service provider such as `gnome-keyring`.

## Build and run

Requirements: Rust stable (MSVC toolchain), Node.js with npm, and Visual Studio with the C++ desktop workload
([Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)).

```bash
npm install
npm run tauri dev     # development, served at http://localhost:2040
npm run tauri build   # release build and installers
```

- Output lands in `src-tauri/target/release/bundle/`. The Windows setup program is NSIS, built from
  `src-tauri/windows/installer.nsi`, and upgrades an existing installation in place.
- After a build on Windows, the NSIS setup is copied to `Nextcloud\Projects\Installers\` when that folder exists,
  and older simple-mail installers there are deleted.
- Data is stored in `~/.simple-mail/` (database `mail.db`).
- Every stored setting travels with the settings sync unless `settings_sync_local.rs` names it per PC with its
  reason; a test fails on any table or column that is neither.

## Relation to the original

The upstream history is not available locally, so this lists what this repository has added since it was forked
from Simple Mail by Cortexist, without telling which of it the original has since gained. The original is at
[cortexist/simple-mail](https://github.com/cortexist/simple-mail), where its author can be supported.

- Conversations, the chat view and the reply box with formatted text, images and code blocks.
- Folding of quoted text, forwards and learned signatures.
- Server folder management, multi-select, drag to folders, mark all read, standard folders per account.
- Attachment preview and menu, editable blocked file types, remote image blocking with remembered senders.
- Delayed send with the Outbox, star reminders, unsubscribe, IMAP IDLE.
- Google sign-in, MX-based discovery, login test before saving, one server login for calendar and contacts.
- Meeting invitations sent and answered, iCalendar import, calendar drag and typed times.
- Tasks view, contact colours and pictures.
- Settings sync across PCs, separate message windows, registration as a Windows mail client.
- Decision model support, No-reply Detection, the AI Draft button in the reply box.
- Keyboard shortcuts for sections, folders, zoom and send now; regional date and time settings.
- Security hardening of received mail, the sync server, SMTP and calendar output.

## License

[MIT](LICENSE) &copy; 2026 Cortexist, LLC; changes &copy; 2026 Espen Laget

[Privacy policy](PRIVACY.md) · [Terms of service](TERMS.md)
