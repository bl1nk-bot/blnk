# oidc-proxy

Cloudflare Worker ที่ตรวจสอบสิทธิ์โทเค็น OIDC ของ GitHub Actions และส่งต่อคำขอไปยัง API ต้นทาง โดยฉีดคีย์ API จริงเข้าไปในคำขอ ทำให้เวิร์กโฟลว์ CI เรียกใช้ API ได้โดยไม่ต้องเก็บความลับอายุยาวใน GitHub

## วิธีการทำงาน

```
GitHub Actions (โทเค็น OIDC) → Worker (ตรวจสอบ JWT, ฉีดคีย์ API) → API ต้นทาง
```

1. เวิร์กโฟลว์ GitHub Actions สร้างโทเค็น OIDC ที่มี audience ที่กำหนดไว้
2. เวิร์กโฟลว์ส่งคำขอไปยังพร็อกซี โดยใช้โทเค็น OIDC เป็นคีย์ API
3. พร็อกซีตรวจสอบ JWT กับ JWKS ของ GitHub และตรวจสอบ issuer, audience, อายุ และ repository
4. หากถูกต้อง คำขอจะถูกส่งต่อไปยัง API ต้นทาง พร้อมคีย์ API จริงที่ถูกฉีดเข้าไป

## การตั้งค่า

```bash
cd oidc-proxy
npm install
```

## การกำหนดค่า

แก้ไข `wrangler.toml` ให้เหมาะกับต้นทางของคุณ

| ตัวแปร | คำอธิบาย |
|---|---|
| `OIDC_ISSUER` | `https://token.actions.githubusercontent.com` |
| `OIDC_AUDIENCE` | audience ที่เวิร์กโฟลว์ของคุณร้องขอ (เช่น `goose-oidc-proxy`) |
| `MAX_TOKEN_AGE_SECONDS` | ขอบเขตบนที่ผู้ปฏิบัติงานกำหนดสำหรับอายุของ `iat` (หน่วยเป็นวินาที, ค่าเริ่มต้น: `1200` = 20 นาที) ใช้เพิ่มเติม **จากการตรวจ** `exp` ของ IdP ไม่ได้ใช้แทน |
| `MAX_REQUESTS_PER_TOKEN` | จำนวนคำขอสูงสุดต่อโทเค็น OIDC (ค่าเริ่มต้น: `200`) |
| `RATE_LIMIT_PER_SECOND` | จำนวนคำขอสูงสุดต่อวินาทีต่อโทเค็น (ค่าเริ่มต้น: `2`) |
| `ALLOWED_REPOS` | *(ไม่บังคับ)* รายการ `owner/repo` คั่นด้วยเครื่องหมายจุลภาค |
| `ALLOWED_REFS` | *(ไม่บังคับ)* ref ที่อนุญาต คั่นด้วยเครื่องหมายจุลภาค |
| `UPSTREAM_URL` | URL ฐานของ API ต้นทาง |
| `UPSTREAM_AUTH_HEADER` | ชื่อ header ของคีย์ API (เช่น `x-api-key`, `Authorization`) |
| `UPSTREAM_AUTH_PREFIX` | *(ไม่บังคับ)* คำนำหน้าก่อนคีย์ (เช่น `Bearer`) ไม่ต้องใส่หากเป็นค่าดิบ |
| `CORS_ORIGIN` | *(ไม่บังคับ)* origin ของ CORS ที่อนุญาต |
| `CORS_EXTRA_HEADERS` | *(ไม่บังคับ)* header เพิ่มเติมที่อนุญาตสำหรับ CORS |

ตั้งค่าคีย์ API ของต้นทางเป็น secret:

```bash
npx wrangler secret put UPSTREAM_API_KEY
```

## ตัวอย่างการใช้งานใน GitHub Actions

### ตัวอย่าง: Anthropic

**wrangler.toml**

```toml
UPSTREAM_URL = "https://api.anthropic.com"
UPSTREAM_AUTH_HEADER = "x-api-key"
CORS_EXTRA_HEADERS = "anthropic-version"
```

**Workflow**

```yaml
permissions:
  id-token: write

steps:
  - name: Get OIDC token
    id: oidc
    uses: actions/github-script@v7
    with:
      script: |
        const token = await core.getIDToken('goose-oidc-proxy');
        core.setOutput('token', token);
        core.setSecret(token);

  - name: Call API through proxy
    env:
      ANTHROPIC_BASE_URL: https://oidc-proxy.your-subdomain.workers.dev
      ANTHROPIC_API_KEY: ${{ steps.oidc.outputs.token }}
    run: goose run --recipe my-recipe.yaml
```

### ตัวอย่าง: OpenAI

**wrangler.toml**

```toml
UPSTREAM_URL = "https://api.openai.com"
UPSTREAM_AUTH_HEADER = "Authorization"
UPSTREAM_AUTH_PREFIX = "Bearer"
```

**Workflow**

```yaml
permissions:
  id-token: write

steps:
  - name: Get OIDC token
    id: oidc
    uses: actions/github-script@v7
    with:
      script: |
        const token = await core.getIDToken('goose-oidc-proxy');
        core.setOutput('token', token);
        core.setSecret(token);

  - name: Call API through proxy
    env:
      OPENAI_BASE_URL: https://oidc-proxy.your-subdomain.workers.dev
      OPENAI_API_KEY: ${{ steps.oidc.outputs.token }}
    run: goose run --recipe my-recipe.yaml
```

## การทดสอบ

```bash
npm test
```

## การติดตั้ง

```bash
npx wrangler secret put UPSTREAM_API_KEY
npm run deploy
```

## งบโทเค็นและการจำกัดอัตราคำขอ

โทเค็น OIDC แต่ละตัวถูกติดตามด้วย `jti` (JWT ID) ผ่าน Durable Object ซึ่งให้ผลดังนี้

- **งบโทเค็น**: แต่ละโทเค็นจำกัดจำนวนคำขอทั้งหมดที่ `MAX_REQUESTS_PER_TOKEN` (ค่าเริ่มต้น: 200) เมื่อหมดงบ พร็อกซีจะตอบ `429` พร้อม `{"error": "งบโทเค็นหมด"}`
- **การจำกัดอัตรา**: แต่ละโทเค็นจำกัดคำขอที่ `RATE_LIMIT_PER_SECOND` ต่อวินาที (ค่าเริ่มต้น: 2) เมื่อเกินพร็อกซีจะตอบ `429` พร้อม `{"error": "Rate limit exceeded"}` และ header `Retry-After: 1`

ทั้งสองข้อจำกัดถูกบังคับใช้แบบอะตอมิก Durable Objectประมวลผลคำขอทีละรายการต่อโทเค็น จึงไม่มี race condition

## อายุของโทเค็นและวันหมดอายุ

พร็อกซีบังคับใช้ **ทั้งสองเงื่อนไข** และโทเค็นต้องผ่านทั้งคู่

1. claim `exp` ของ IdP (บังคับใช้เสมอ)
2. ขีดจำกัด `MAX_TOKEN_AGE_SECONDS` เทียบกับ `iat` เมื่อมีการกำหนดค่า (ค่าเริ่มต้น: `1200` วินาที = 20 นาที)

`MAX_TOKEN_AGE_SECONDS` เป็นขอบเขตบนที่เข้มงวดกว่า **เพิ่มเติมจาก** `exp` จึงไม่สามารถยืดอายุโทเค็นให้เกิน `exp` ได้ โทเค็นของ GitHub OIDC มี `exp = iat + 300` (ประมาณ 5 นาที) ดังนั้นสำหรับเวิร์กโฟลว์ที่รันนานกว่านั้น ให้ **เรียก `core.getIDToken()` ใหม่เพื่อรีเฟรชโทเค็น** แทนการพึ่งพา `MAX_TOKEN_AGE_SECONDS`
