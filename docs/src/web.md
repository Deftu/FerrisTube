# The web

An extension can only contact the sites listed in its manifest:

```json
"permissions": { "sites": ["api.example.org"] }
```

Write full names in small letters, without `https://`, `*`, a path or a port. You can list up to 10. Names on a local network, such as `localhost` or `nas.local`, don't work.

## Sending a request

`web::send` returns a number right away. The answer arrives later in a `response` event with the same number:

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

Keep the number, because another video may be playing by the time the answer arrives. [Ask a website](recipes.md#ask-a-website) is a complete example.

## What you get back

An answer has a `status` and a `body`, but no headers. Errors such as 404 or 500 count as answers too, so check the status.

If there's no answer, you get a `web-problem`:

| Problem | Why |
| --- | --- |
| `unreachable` | No connection, a wrong certificate, or no complete answer within 15 seconds |
| `left-the-site` | The site redirected the request to one that isn't in your manifest, or redirected it more than 5 times |
| `too-big` | The answer has more than 4 MB |

FerrisTube doesn't retry failed requests.

## Limits

| What | Limit |
| --- | --- |
| Requests | 1 a second, or 10 at once after a pause |
| Requests that wait for an answer | 4 |
| Body that you send | 256 KB |
| Headers that you send | 20 |
| Address | 4096 bytes |

If you go over a limit, `web::send` returns `too-often` or `too-big`.

## What FerrisTube takes care of

- It only uses HTTPS on the standard port. It refuses addresses with a user name, a password or a port.
- It sends `user-agent: FerrisTube/` followed by its version, unless you set your own.
- It stores no cookies and sends no referrer. You can't set `host`, `cookie`, `content-length`, `connection`, `expect`, `te`, `trailer`, `transfer-encoding`, `upgrade` or any header that starts with `proxy-`.
- It refuses names that resolve to an address on a local network.

## Privacy and server load

Every site sees the user's IP address and whatever you send it. If you send a video's ID, the site learns what the user is watching, and FerrisTube warns about that before the extension is installed. Send only what you need.

Ask once for each video instead of once a second. You can save answers in the [store](data.md#the-store) so that the same video doesn't need a second request.
