# Audiobooks may arrive by BitTorrent, and the app uploads nothing

The prior survey rejected AudiobookBay because its download button hides behind a
member login. That was a verdict about the button, not about the swarm: the
post page prints the infohash and its trackers, and `itorrents.net` serves a
valid `.torrent` for that hash with no account. Verified 2026-11-29 on *Ready
Player One* — hash `7db06eca…`, a 48 KB `application/x-bittorrent` file, no
challenge. For the six titles probed from the shelf, AudiobookBay carried all
six, at 128 kbps M4B for three of them, which no plain-HTTP source matched.

So acquisition gains a third route: a result that carries an infohash, or a hash
the person pastes, becomes a `.torrent`; an in-process Rust client (`librqbit`,
Apache-2.0, active, custom storage) downloads it into app-private staging; the
finished files land in the library folder through the same landing sink as an
HTTP download, so scan, pairing and the shelf do not know the difference.
**Upload is disabled** and the app never seeds.

What this does not do: it never creates an account, stores a cookie or automates
a login anywhere. A source that requires one is recorded and stops at the login
boundary, as `docs/sources/README.md` already says. The discarded alternative
was a disposable account created by the app; that puts a fabricated identity and
a credential store inside a local-first reader, and it is a different legal
posture from opening a file the person already has.

The cost is worth stating where the code will be read. Even with upload disabled,
a BitTorrent client announces the hash to trackers and the DHT and is visible by
IP in the swarm; a one-way HTTP GET is not. That is the price of the only source
that had every probed title at better than 64 kbps, and it is why the route is
opt-in per download rather than the default, why the queue must show a download
as a torrent, and why a magnet is accepted when handed over but never generated.

Rejected as well: magnet-first onboarding. The infohash is already public and the
`.torrent` is one request away, so a magnet would add DHT resolution for no gain
and would make the app's first act a swarm announcement.
