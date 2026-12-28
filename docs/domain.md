# Domain and DNS setup

> **Fork notice:** The Cloudflare zone, Worker subdomains, and email routing records below document the original upstream `daedlock/hyperbox` setup. Replace them with your own domain and Cloudflare account before deploying k.box services.

## Service hostnames

| Hostname | Purpose | Configuration |
| --- | --- | --- |
| `kbox.khandal.tech` | Docs and landing site | Fork owner site |
| `book.k.box` | Booking service | Worker `kbox-booking` (`services/booking/wrangler.jsonc`) |
| `r2.k.box` | Signature logos and link icons | Worker `kbox-images` (`services/images/wrangler.jsonc`), R2 bucket |
| `t.k.box` | Optional telemetry collector | Worker `kbox-telemetry` (`services/telemetry/wrangler.jsonc`) |
| `notify.k.box` | Transactional booking mail (`book@notify.k.box`) | Separate subdomain protects apex mail reputation |

## Required DNS records

| Type | Name | Purpose |
| --- | --- | --- |
| Worker route | `book`, `r2`, `t` | Managed automatically by Worker custom domains |
| MX | `@` | Cloudflare Email Routing (`route1/2/3.mx.cloudflare.net`) |
| TXT | `@` | Single apex SPF record: `v=spf1 include:_spf.mx.cloudflare.net ~all` |
| TXT | `cf2024-1._domainkey` | DKIM for forwarded mail (managed by Email Routing) |
| MX / TXT | `cf-bounce` | Bounce return path and SPF for apex Email Sending |
| TXT | `cf-bounce._domainkey` | DKIM for apex Email Sending (`d=k.box`) |
| MX / TXT | `cf-bounce.notify` | Bounce return path and SPF for booking mail |
| TXT | `cf-bounce._domainkey.notify` | DKIM for booking mail (`d=notify.k.box`) |
| TXT | `_dmarc.notify` | `v=DMARC1; p=reject;` (strict policy for booking mail) |
| TXT | `_dmarc` | `v=DMARC1; p=quarantine; rua=mailto:dmarc@k.box` |
| TXT | `@` | `google-site-verification=…` (do not delete once verified) |

## Mail routing and sending

- **Email Routing:** forward role aliases (`support@`, `security@`, `hello@`, `privacy@`, `abuse@`, `legal@`, `postmaster@`, `dmarc@`) to your verified mailbox. For k.box, public contact and security disclosure go to `contact@khandal.tech`. Keep catch-all off (drop).
- **Email Sending:** the booking Worker sends transactional mail through its `EMAIL` binding (`MAIL_FROM` in `services/booking/wrangler.jsonc`). On the Cloudflare Workers Free plan, Email Sending delivers only to verified account addresses; sending to external users requires Workers Paid.

Inspect records from `services/booking/`:

```sh
./deploy.sh email routing dns get <domain>
./deploy.sh email sending dns get <domain>
```

Add a forwarding rule:

```sh
./deploy.sh email routing rules create <domain> \
  --match-type literal --match-field to --match-value <alias>@<domain> \
  --action-type forward --action-value <destination> --name "<alias>@ to owner"
```

## HTTPS settings

- SSL/TLS mode: **Full (strict)**
- **Always Use HTTPS:** on
- Minimum TLS: **1.2** (TLS 1.3 on)
- **HSTS:** enable only after every hostname serves valid HTTPS

## Verify DNS and endpoints

```sh
doh() { curl -s -H 'accept: application/dns-json' "https://cloudflare-dns.com/dns-query?name=$1&type=$2"; }
doh <domain> NS
doh <domain> MX
doh <domain> TXT
doh _dmarc.<domain> TXT
doh cf-bounce.notify.<domain> MX
doh cf-bounce._domainkey.notify.<domain> TXT
doh _dmarc.notify.<domain> TXT
curl -sI https://kbox.khandal.tech/ | head -1
curl -s https://kbox.khandal.tech/.well-known/security.txt
curl -sI https://book.k.box/ | grep -i -e '^HTTP' -e '^location'
```

*Historical upstream note (do not reuse for k.box):* `daedlock/hyperbox` used Namecheap (`arya.ns.cloudflare.com`, `pete.ns.cloudflare.com`), zone ID `9a4eba05ee354ee8e2e9d3a1b17f72e4`, Pages project `hushbox` (`hushbox-9rr.pages.dev`), and legacy Worker `hushbox-booking` / `kbox-booking.hossam-saraya.workers.dev`.
