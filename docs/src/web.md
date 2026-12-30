# The web

An extension can ask the sites that its manifest names, and no others:

```json
"permissions": { "sites": ["api.example.org"] }
```

Write whole names in small letters, without `https://`, `*`, a path or a port. You can name 10. Names from a local network, such as `localhost` or `nas.local`, don't work.

## Asking

`web::send` never waits. It returns a number, and the answer comes later as a `response` event with the same number:

```rust
let request = Request {
    method: Method::Get,
    address: "https://api.example.org/notes".to_owned(),
    headers: vec![("accept".to_owned(), "application/json".to_owned())],
    body: Vec::new(),
};
match web::send(&request) {
    Ok(number) => WAITING.set(Some(number)),
    Err(refusal) => log::write(&format!("Not sent: {refusal:?}")),
}
```

Keep the number. By the time the answer comes, another video may be playing. The recipe [Ask a website](recipes.md#ask-a-website) is a complete example.

## What comes back

An answer has a `status` and a `body`. You don't get its headers. A status such as 404 or 500 is an answer too, so check it.

Otherwise you get a `web-problem`:

| Problem | Why |
| --- | --- |
| `unreachable` | No connection, a wrong certificate, or no complete answer within 15 seconds |
| `left-the-site` | The site sent the request on to a site that isn't in your manifest, or more than 5 times |
| `too-big` | The answer has more than 4 MB |

FerrisTube doesn't try again by itself.

## Limits

| What | Limit |
| --- | --- |
| Requests | 1 a second, or 10 at once after a pause |
| Requests that wait for an answer | 4 |
| Body that you send | 256 KB |
| Headers that you send | 20 |
| Address | 4096 bytes |

Beyond that, `web::send` returns `too-often` or `too-big`.

## What FerrisTube does by itself

- It only uses HTTPS on the usual port. Addresses with a user name, a password or a port are refused.
- It sends `user-agent: FerrisTube/` with its version. You can send your own instead.
- It has no cookies and sends no referrer. You can't set `host`, `cookie`, `content-length`, `connection`, `expect`, `te`, `trailer`, `transfer-encoding`, `upgrade` or a header that starts with `proxy-`.
- It refuses names that lead to an address in a local network.

## Being a good guest

Every site sees the person's IP address and whatever you send. If you send the ID of the video, the site learns what they watch, and FerrisTube says so before installing. Send only what you need, and ask once for each video instead of once a second.

You can keep answers in the [store](data.md#the-store), so the same video doesn't ask twice.
