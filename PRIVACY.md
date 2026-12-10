# Privacy policy

Effective: 2026-12-10

## What the application is
- simple-mail is a desktop mail, calendar and contacts client that runs on the person's own computer.
- There is no simple-mail server. The publisher receives no data from the application.
- The application contains no telemetry, analytics or advertising.

## What is stored, and where
- Mail, calendars, contacts, tasks and settings are kept in a local database in the user profile (`.cortexist\mail\mail.db`).
- Passwords, Google sign-in tokens and AI keys are encrypted with AES-256-GCM before they are stored. The key is kept in the operating system's credential store (Windows Credential Manager, macOS Keychain or Linux Secret Service).
- Keys for the agent server are stored only as SHA-256 hashes.

## Mail, calendar and contact servers
- The application connects to the servers of the accounts the person configures, to read, send and synchronise their mail, calendars and contacts.
- While an account is being added, the domain of its address is looked up in Mozilla's mail configuration database (autoconfig.thunderbird.net) and at the domain's own configuration addresses, to find its server settings.
- Unsubscribe, when pressed, contacts the address the sender's message names for unsubscribing.

## Sign-in with Google
- Sign-in with Google is used only when the person chooses it for an account. It requests three scopes:
  - `https://mail.google.com/`: reading, organising and sending the account's mail over IMAP and SMTP.
  - `https://www.googleapis.com/auth/calendar`: showing and synchronising the account's calendars over CalDAV.
  - `https://www.googleapis.com/auth/contacts`: showing and synchronising the account's contacts over CardDAV.
- Google user data is used only to show and synchronise the person's own mail, calendars and contacts on their own computer.
- It is not sold, not used for advertising, and not transferred to anyone, except to an AI provider the person switches on (below) and to the person's own other computers through settings sync (below).
- Access is revoked at https://myaccount.google.com/permissions, and by removing the account from the application.

## AI features
- AI features are off by default, and each one is switched on per account.
- With AI on, message data goes to the endpoint the person configures, and nowhere else:
  - Junk and Priority sorting of new Inbox mail: sender name and address, To recipients, subject, the first 500 characters of the text and the message headers; for the decision model also counts of the person's earlier handling of that sender (messages received and replied to, moves to Priority or Regular, marks as junk or not junk, whether the sender is a contact).
  - No-reply detection: reply address, sender, subject, the first 300 characters of the text and the headers.
  - Drafting a reply: the full text, sender and subject of the message replied to, any instructions typed, and sender, date, subject and the first 300 characters of related earlier messages.
- With AI on, excerpts of mail from Google accounts go to that provider too.
- A local model endpoint keeps the data on the computer.

## Settings sync
- Settings sync copies accounts, server settings (passwords and sign-in tokens included), AI settings and other settings between the person's own computers.
- The settings are encrypted with AES-256-GCM under a key derived from the person's passphrase (Argon2id), and stored as a hidden folder ("Simple Mail Settings") in a mail account the person chooses, or in a file the person exports.

## Local sync server and agent server
- Both are off until switched on in Settings, and stop when the application closes.
- The sync server offers the person's calendars and contacts over CalDAV and CardDAV to devices that sign in with a user name and password set in Settings, at the address chosen there (default 127.0.0.1:5232).
- The agent server listens on the computer only (loopback) and answers programs holding a key created in Settings. It can list accounts, search, read, send, move and delete mail, write a draft and run classification, for accounts where external access is switched on.

## Update check
- While "Check for updates" is on (the default), the application asks GitHub for the latest release file, 30 seconds after start and once a day. GitHub sees the computer's IP address; no account data is sent.

## Content in messages
- Pictures from the internet are not loaded until the person chooses "Load images" for the message, its sender or its domain.
- Links open in the default web browser only when clicked; mailto links open the application's own compose window.
- No picture or logo for a sender is fetched from any other service.

## Keeping and deleting data
- Removing an account removes its data from the computer, except mail still shown by another account on the same login. Removing the data folder removes everything.
- Mail, calendars and contacts on the servers are not affected.

## Contact
- Questions and requests: https://github.com/ezpl/simple-mail/issues
