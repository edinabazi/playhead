# Integrations Broker

Playhead does not ship Last.fm or SoundCloud provider secrets in production builds.

The production app only embeds `PLAYHEAD_INTEGRATIONS_BROKER_URL`, which points to a Cloudflare
Worker. The Worker keeps provider credentials in Cloudflare secrets and exposes only the narrow
operations the desktop app needs:

- Last.fm auth token creation, session exchange, and signed track actions
- SoundCloud OAuth URL creation and token exchange/refresh

## Deployed Worker

```text
https://playhead-integrations-broker.edin-cee.workers.dev
```

## Worker Secrets

Set these on the Worker with `wrangler secret bulk` or `wrangler secret put`:

```text
LASTFM_API_KEY
LASTFM_SHARED_SECRET
SOUNDCLOUD_CLIENT_ID
SOUNDCLOUD_CLIENT_SECRET
```

`SOUNDCLOUD_REDIRECT_URI` is a non-secret Worker variable in `wrangler.jsonc` and defaults to:

```text
playhead://soundcloud/callback
```

## Release Build Config

Set this repository variable for GitHub Actions:

```text
PLAYHEAD_INTEGRATIONS_BROKER_URL=https://playhead-integrations-broker.edin-cee.workers.dev
```

Keep provider secrets on the Worker. Values compiled into the desktop binary can be recovered.

## Local development

From the repository root, install the Worker's dependencies and check its types.

```sh
cd workers/integrations-broker
npm ci
npm run typecheck
npm run dev
```

To test against that instance, set `PLAYHEAD_INTEGRATIONS_BROKER_URL` to the local Worker URL
in the shell that launches the app. For a production deployment, run `npm run deploy` from
the Worker directory with the intended Cloudflare account.
