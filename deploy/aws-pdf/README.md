# PDF renderer on AWS Lambda (#452)

The `actaz-pdf` Lambda function turns page source from the ActaZ app into PDF/A-2b files with [`@pdfs/lambda-pdf`](https://github.com/luisfelipeluis49/lambda-pdf). It is the production host; Cloudflare Workers Free stays for trials and the demo ([ADR 0088](../../docs/adr/0088-pdf-engine.md)).

- `src/adapter.mjs` converts a Function URL payload format 2.0 event (including `isBase64Encoded` bodies) into a standard `Request` and streams the `Response` back over `awslambda.HttpResponseStream`. Every validation, size, PDF/A, and constant-time bearer-token check lives only in [../cloudflare-pdf/src/handler.ts](../cloudflare-pdf/src/handler.ts).
- `src/index.mjs` loads the hash-checked `engine.wasm` once per cold start, reads the bearer token from SSM Parameter Store at the first request, and exports the `awslambda.streamifyResponse` handler.
- `scripts/build.mjs` extracts `engine.wasm` with [../cloudflare-pdf/scripts/engine.mjs](../cloudflare-pdf/scripts/engine.mjs), strips TypeScript types from `handler.ts`, and writes a self-contained ESM bundle to `build/bundle/` (git-ignored).
- `template.yaml` deploys the `arm64` `nodejs24.x` function, its least-privilege role, and a public streaming Function URL.
- `tests/pdf-lambda.test.mjs` runs the Lambda adapter and the built bundle with the real engine (`npm run test:js`).

## Token storage

The shared bearer token is stored as a standard **SSM Parameter Store `SecureString`** (free tier, KMS-encrypted at rest) and read at an instance's first request via the runtime's `@aws-sdk/client-ssm`, then kept. It never appears in `template.yaml`, CloudFormation parameters or outputs, Lambda environment variables, or shell arguments; while it cannot be read or is empty, every request is refused with `401`, and the next request reads it again.

## AWS choices (checked against current docs)

- **Response streaming (`RESPONSE_STREAM`):** buffered synchronous Function URLs cap responses at **6 MB** (less after base64 encoding binary PDFs), whereas [`awslambda.streamifyResponse`](https://docs.aws.amazon.com/lambda/latest/dg/configuration-response-streaming.html) with `awslambda.HttpResponseStream.from` raises the response limit to **200 MB** ([Lambda quotas](https://docs.aws.amazon.com/lambda/latest/dg/gettingstarted-limits.html)) and streams raw PDF bytes with no base64 overhead, covering the app's 25 MB cap.
- **Runtime and architecture:** [`nodejs24.x` on `arm64`](https://docs.aws.amazon.com/lambda/latest/dg/lambda-runtimes.html) (Amazon Linux 2023, supported through April 30, 2028) matches the repository's Node 24 toolchain and runs async handlers with `@aws-sdk/client-ssm` pre-installed.
- **Function URL permissions (`AuthType: NONE`):** current [Function URL auth docs](https://docs.aws.amazon.com/lambda/latest/dg/urls-auth.html) require **both** `lambda:InvokeFunctionUrl` (`FunctionUrlAuthType: NONE`) and `lambda:InvokeFunction` (`InvokedViaFunctionUrl: true`, so direct SDK/CLI invokes are not opened). The bearer token check in `handler.ts` protects the endpoint. Events follow [payload format 2.0](https://docs.aws.amazon.com/lambda/latest/dg/urls-invocation.html).
- **No logs:** by default Lambda emits `START`, `END`, and `REPORT` lines plus `stdout`/`stderr` to CloudWatch Logs ([CloudWatch Logs](https://docs.aws.amazon.com/lambda/latest/dg/monitoring-cloudwatchlogs.html), [Node.js logging](https://docs.aws.amazon.com/lambda/latest/dg/nodejs-logging.html)). The execution role grants **no** `logs:*` permissions, so Lambda runs normally and drops all log output — no client document text or metadata is written to CloudWatch Logs (free CloudWatch invocation/error metrics still work).
- **Memory, timeout, and concurrency:** Lambda scales CPU linearly with memory (`1769 MB` = 1 full vCPU). Measured locally with Node 24 and `@pdfs/lambda-pdf` 0.8.7 (bundle: 7.5 MB unpacked, 2.9 MB zipped; WASM compile: 66 ms):
  - 1 paragraph (first render): 1 page, 8 KiB PDF, 168 ms, 123 MB RSS.
  - 40 paragraphs (13 KiB HTML): 5 pages, 20 KiB PDF, 13 ms, 131 MB RSS.
  - 508 KiB prose: 224 pages, 926 KiB PDF, 200 ms, 191 MB RSS.
  - 508 KiB short lines: 746 pages, 3.0 MiB PDF (~4.0 MiB if base64-encoded), 412 ms, 262 MB RSS.
  Defaulting to **1,769 MB** gives plenty of headroom above the 262 MB peak RSS and a full vCPU for single-threaded WASM rendering (so wall time drops while GB-second cost stays nearly flat). Timeout defaults to **20 s**, below the app's 30 s deadline (`src/services/pdf/service/mod.rs`). `ReservedConcurrency` defaults to `0` (omits `ReservedConcurrentExecutions` via `AWS::NoValue`) so new accounts with a low unreserved concurrency quota can deploy; pass `ReservedConcurrency=10` (or higher) when the account quota allows.

## Set the token

Run in your configured AWS Region before deploying (confirm your selected Region in `~/.aws/config` or AWS Settings):

```sh
# First time, or to rotate the token. Keep it in a private file so it never enters shell history.
(umask 077; openssl rand -hex 32 | tr -d '\n' > ~/pdf-service.token)
aws ssm put-parameter \
    --name /actaz/pdf-service/token \
    --type SecureString \
    --value "file://$HOME/pdf-service.token" \
    --overwrite \
    --query Version \
    --output text
```

To rotate a live token immediately, re-run the commands above, update `PDF_SERVICE_TOKEN` on the ActaZ web server, and recycle warm Lambda containers (for example with `aws lambda update-function-configuration --function-name actaz-pdf --description "rotated $(date -u +%Y%m%dT%H%M%SZ)"`).

## Deploy

Run from this folder after `npm ci` in the repository root (uses the exact `@pdfs/lambda-pdf` pinned in `package-lock.json`), targeting a private S3 artifacts bucket in the same AWS Region:

```sh
node scripts/build.mjs
aws cloudformation package \
    --template-file template.yaml \
    --s3-bucket <deploy-artifacts-bucket> \
    --output-template-file build/packaged.yaml
aws cloudformation deploy \
    --template-file build/packaged.yaml \
    --stack-name actaz-pdf \
    --capabilities CAPABILITY_IAM
```

To cap concurrency when the account quota allows it, add `--parameter-overrides ReservedConcurrency=10`.

Read the Function URL and configure `PDF_SERVICE_URL` and `PDF_SERVICE_TOKEN` on the ActaZ web server (see "PDF files" in [docs/deploy.md](../../docs/deploy.md)):

```sh
aws cloudformation describe-stacks \
    --stack-name actaz-pdf \
    --query "Stacks[0].Outputs[?OutputKey=='PdfServiceUrl'].OutputValue" \
    --output text
```

## Update the engine

1. Change the version of `@pdfs/lambda-pdf` in `package.json` and the SHA-256 hash in [../cloudflare-pdf/scripts/engine.mjs](../cloudflare-pdf/scripts/engine.mjs).
2. Run `npm run test:js`.
3. Draw a long draft and an invoice with more than one page, inspect the pages, and check both files with [veraPDF](https://verapdf.org) (flavour 2b).
4. Rebuild and redeploy with the commands under **Deploy**.

## Remove everything

```sh
aws cloudformation delete-stack --stack-name actaz-pdf
aws cloudformation wait stack-delete-complete --stack-name actaz-pdf
aws ssm delete-parameter --name /actaz/pdf-service/token
```

Remove the uploaded zip object from `<deploy-artifacts-bucket>` if you no longer need the deployment artifact.
