# Simple Mail

This repository, [ezpl/simple-mail](https://github.com/ezpl/simple-mail), is a further development of
[Simple Mail by Cortexist](https://github.com/cortexist/simple-mail), maintained separately. It is not the original
and is not published by Cortexist.

A desktop client for mail, calendar, contacts and tasks, built with Tauri 2, Svelte 5 and Rust. Releases are for Windows only, as an NSIS setup.

## Conversations as chat

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/chat-view-light.png">
  <img alt="A conversation as message cards, the sent reply on the right, with the reply box underneath" src="./screenshots/chat-view.png">
</picture>

- A conversation reads as a chat: each message is a card, and sent messages sit on the right.
- The reply box sits under the conversation; a reply is written without opening an editor.

## AI sorts the mail

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/ai-sorting-light.png">
  <img alt="A phishing message in Junk, with its AI scores and an authentication warning" src="./screenshots/ai-sorting.png">
</picture>

- With AI on, each new Inbox message is scored for spam, phishing and need of attention; the scores show on the
  message.
- Spam and phishing move to Junk; mail that needs attention is marked Priority.
- AI is off by default; a local language model keeps the mail on the PC.

## Mail

### Accounts
- IMAP for incoming mail and SMTP for sending, with any number of accounts.
- Server settings are discovered from the address, including through the domain's MX record, and the IMAP and SMTP
  login is tested before an account is saved.
- **Sign in with Google** signs in through the browser and uses the token for IMAP, SMTP, CalDAV and CardDAV; it
  needs a Google client ID and secret in `~/.simple-mail/google-oauth-client.json`. Without it, Gmail takes an
  app password.
- **Standard folders** chooses, per account, which server folder serves as Sent, Drafts, Deleted Items, Junk and
  Archive.

### Conversations and the reply box

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/conversation-thread-light.png">
  <img alt="A conversation expanded in the message list, each reply on its own row" src="./screenshots/conversation-thread.png">
</picture>

- Mail is shown as conversations; each row has an expand arrow, a folder chip, and each message in an open
  conversation is marked Received, Replied, Forwarded or Sent.
- **Chat view** shows a conversation as message cards with the user's own messages on the right; **Toggle view**
  switches to **Classic view**. The order is chosen in Settings (Newest at the top or Newest at the bottom).
- The reply box under a conversation takes formatted text, pasted images and dropped files, and grows with its text.
  **Reply in full editor** moves the reply to the full editor.
- Code blocks in the editor detect their language, are coloured, and are formatted with **Format** (JSON, HTML,
  CSS, JavaScript and TypeScript).
- Quoted text and signatures are folded behind **Show quoted text** and **Show signature**; each sender's signature
  is learned from their stored mail.
- Replies and forwards carry a line and a header block above the original.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/code-block-light.png">
  <img alt="A coloured JSON code block in a received message" src="./screenshots/code-block.png">
</picture>

### Message list

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/message-list-light.png">
  <img alt="Priority and Regular tabs over conversations with reply counts and coloured senders" src="./screenshots/message-list.png">
</picture>

- **Priority** and **Regular** split the inbox; a filter shows all, starred only or unread only.
- Contacts carry muted colours, one hue per sender domain, and their pictures where one is set.
- Several messages are selected with checkboxes or Ctrl+A and acted on together; Escape clears the selection.
- Messages are dragged onto a folder to move them.

### Folders

<picture>
  <source media="(prefers-color-scheme: light)" srcset="./screenshots/folders-light.png">
  <img alt="The folder pane with pinned and coloured folders" src="./screenshots/folders.png">
</picture>

- **New folder**, **Rename**, **Move to**, **Pin**, **Colour** and **Empty folder** in the folder menu; server
  folders are created, moved, renamed and deleted on the server.
- **Mark all read** marks every message in a folder as read.

### Reading
- Attachments open in an in-app **Preview**, and each has a menu with Preview, Open, Copy and Save As….
- **Blocked file types** (Settings, Mail) are saved, never opened or previewed; the list is editable and
  **Restore default** brings back the built-in list of executable and archive types.
- Remote images are blocked until **Load images**; images can always load from a sender or a domain, and junk mail
  never loads them.
- A failed SPF, DKIM or DMARC result from the receiving server shows **Authentication warning** or **Sender not
  verified**.
- **Unsubscribe** in the message header uses the mailing list's own unsubscribe address.
- Messages, `.eml` files and `mailto:` links open in a window of their own; the app registers as a Windows mail
  client.

### Sending and stars
- **Delayed send** holds a sent message in the Outbox for 5, 10, 20 or 30 seconds, with **Send now** and
  **Cancel sending**; the Outbox shows each message's state and retries failed sends.
- A star can carry a reminder (**Remind me**: later today, tonight, tomorrow, this weekend, next week, in a month,
  or a picked date and time); a due reminder offers **Done** and **Postpone**.
- New Inbox mail appears within a second through IMAP IDLE; other folders follow the sync interval.

### Search

| Operator | Matches |
|----------|---------|
| `from:` `to:` `subject:` | Sender, any recipient, subject |
| `label:` | Gmail label, exact; quote names with spaces |
| `is:` | `read`, `unread`, `starred`, `replied`, `pinned`, `priority`, `regular` |
| `has:attachment` | Messages with an attachment |
| `re:` | JavaScript regular expression over subject, sender and body |

- Bare words match subject, sender and the body of downloaded messages; clauses are combined with AND.
- **Download all messages** (per account, needs a **Storage limit** in Settings, General) keeps every body on the
  PC so search covers all of them.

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
- **Calendar** syncs over CalDAV, with Day, Week and Month views, recurring and all-day events, alerts, attendees
  and online meetings.
- **Invitations** arrive as invitation cards with **Accept**, **Tentative** and **Decline**; the reply is emailed to
  the organiser. Invitations are sent for meetings, and iCalendar files are imported.
- **Contacts** sync over CardDAV, with favourites, contact lists, muting and **Meet**. Pictures are pasted, dropped
  or taken from the address book.
- **Tasks** shows CalDAV task lists with due dates, priority and repeats; tasks with a due date can show in the
  calendar.
- **Server login** on the account's Calendar and contacts tab finds both the calendar and the contacts address from
  one server address and one login.
- **Local Sync Server** serves contacts and calendars to other devices on the network.

## Settings sync
- **Sync across PCs** carries settings and the whole account setup to other PCs in an encrypted profile.
- The profile is stored in a hidden IMAP folder, "Simple Mail Settings", on a chosen account, or exported to a
  file.
- The passphrase is typed by hand on each PC and never sent anywhere.
- Mail, calendar entries and contacts stay on each PC and come from the servers.
- AI classifications and reply assessments travel by account and Message-ID for the last 30 days, at most 500 of
  each; new ones go out together, at most once per 30 minutes.
- Agent app keys travel as their hashes, so a key works on every PC; a key revoked on one PC is revoked on all.
- Per PC: the last open account and folder, the window zoom, the storage limit, offline download and the Tasks view
  choices. The **Sync across PCs** page lists what travels and what stays.

## AI

Everything AI is off by default. Settings has an **AI** tab with two model APIs, each optional.

### Language model
- **Language Model API**: an OpenAI-compatible API with **Base URL**, **API Key**, **Classify Model**,
  **Draft Model**, **Max Tokens** and **Temperature**. A local server needs no key.
- Writes reply drafts: **AI Draft** in the full editor and in the reply box. Before drafting, earlier mail from the
  same sender or with a related subject is offered as context, and the useful items are picked.
- Makes the decisions below when no decision model is set; then it answers in batches and the same rules apply.

### Decision model
- **Decision Model API**: the TypeSafe System One protocol (Jev), default address `https://api.typesafe.ai/v1`,
  model `jev-latest`. Storing a key switches it on; **Remove key** switches it off.
- When on, it makes every decision; it cannot write drafts.
- It is asked typed yes/no questions and returns a probability for each; code decides from the probabilities:
  - New Inbox mail is asked whether it is spam, phishing and in need of personal attention, given sender,
    recipients, subject, summary and headers. Spam or phishing at 0.85 or above moves it to Junk; attention at 0.7
    or above marks it Priority. A manual Priority or Regular choice is kept, and each message is judged once.
  - Received mail is asked whether its reply address is an unmonitored mailbox. At 0.95 or above the reply buttons
    are disabled; at 0.05 or below it counts as replyable; in between, the address pattern decides.
  - For drafting, each earlier message is asked whether it is useful context; 0.6 or above is used.

### Per-account features
AI Draft has no per-account switch: the AI Draft button is available for every account whenever AI is on and a
language model is set.

- **Junk Filtering** moves spam and phishing to Junk.
- **Priority Detection** marks mail needing attention as Priority.
- **No-reply Detection** disables Reply on mail whose reply address is judged unmonitored; off, the address pattern
  alone decides.
- **External Agent Access** lets the local agent server reach the account.
- **Agent API (MCP)** runs an MCP server on a loopback address only (default `127.0.0.1:8765`). Agents authenticate
  with an app key from **Generate Key**; only a hash of each key is stored, and **Revoke** removes it. Its tools list
  accounts, search, read, send, move and delete mail, write a draft and run classification.

### What must be on
- **Enable AI features** in the AI tab.
- The feature's switch on the account.
- A model: the decision model's key or the language model's base URL; drafting needs the language model.

### Privacy
- Subjects, bodies, senders, recipients and headers go to the configured endpoints.
- A local language model endpoint keeps that data on the PC.
- API keys are encrypted at rest like mail passwords.

## Credential storage
- Mail passwords and API keys are encrypted with AES-256-GCM; the key lives in the OS credential store.
- On Linux this needs a running Secret Service provider such as `gnome-keyring`; without one, saving an account
  fails.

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
