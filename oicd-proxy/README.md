# oicd

Cloudflare Worker ที่ตรวจสอบสิทธิ์ GitHub Actions โทเค็น OIDC และคําขอพร็อกซีไปยัง API ต้นทางด้วยคีย์ API ที่ฉีดเข้ามาสิ่งนี้ช่วยให้เวิร์กโฟลว์ CI เรียกใช้ API โดยไม่ต้องเก็บความลับที่มีอายุยาวนานใน GitHub 

## วิธีการทํางาน

```
GitHub Actions (โทเค็น OIDC) → Worker (ตรวจสอบ JWT, ฉีดคีย์ API) → API ต้นทาง
```

1. เวิร์กโฟลว์ GitHub Actions สร้างโทเค็น OIDC ที่มีกลุ่มเป้าหมายที่กําหนดไว้
2. เวิร์กโฟลว์จะส่งคําขอไปยังพร็อกซีนี้ โดยส่งโทเค็น OIDC เป็นคีย์ API
3. ผู้ใช้ตรวจสอบ JWT กับ JWKS ของ GitHub ตรวจสอบผู้ออก/กลุ่มเป้าหมาย/อายุ/รีโป
4. หากถูกต้อง คําขอจะถูกส่งต่อไปยัง API ต้นทางพร้อมกับ API key จริงที่ถูกฉีดเข้าไป

## การตั้งค่า

```bash
CD OIDC-proxy
ติดตั้ง npm
```

## การกําหนดค่า

แก้ไข 'wrangler.toml' สําหรับต้นทางของคุณ: 
|ตัวแปร |คําอธิบาย |
|---|---|
|'OIDC_ISSUER' |'https://token.actions.githubusercontent.com' |
|'OIDC_AUDIENCE' |กลุ่มเป้าหมายที่เวิร์กโฟลว์ของคุณร้องขอ (เช่น 'goose-oidc-proxy') |
|'MAX_TOKEN_AGE_SECONDS' |ขอบเขตบนที่ผู้ปฏิบัติงานกําหนดสําหรับอายุ 'iat' เป็นวินาที (ค่าเริ่มต้น: '1200' = 20 นาที)ใช้เพิ่ม**รวมถึง** การเคลม 'exp' ของ IdP โดยไม่เคยใช้แทน|
|'MAX_REQUESTS_PER_TOKEN' |คําขอสูงสุดต่อโทเค็น OIDC (ค่าเริ่มต้น: '200') |
|'RATE_LIMIT_PER_SECOND' |คําขอสูงสุดต่อวินาทีต่อโทเค็น (ค่าเริ่มต้น: '2') |
|'ALLOWED_REPOS' |*(ไม่บังคับ)* รายการ 'เจ้าของ/รีโป' คั่นด้วยเครื่องหมายจุลภาค |
|'ALLOWED_REFS' |*(ไม่บังคับ)* อ้างอิงอนุญาตคั่นด้วยเครื่องหมายจุลภาค |
|'UPSTREAM_URL' |URL ฐาน API ต้นทาง |
|'UPSTREAM_AUTH_HEADER' |ชื่อส่วนหัวของคีย์ API (เช่น 'x-api-key', 'Authorization') |
|'UPSTREAM_AUTH_PREFIX' |*(ไม่บังคับ)* คํานําหน้าก่อนกุญแจ (เช่น 'Bearer') — ละเว้นสําหรับค่าดิบ |
|'CORS_ORIGIN' |*(ไม่บังคับ)* แหล่งกําเนิด CORS ที่อนุญาต |
|'CORS_EXTRA_HEADERS' |*(ไม่บังคับ)* ส่วนหัวที่อนุญาตเพิ่มเติมสําหรับ CORS |
ตั้งค่าคีย์ API ต้นทางของคุณเป็นความลับ:

'''bash
NPX Wrangler ลับ UPSTREAM_API_KEY
```

### ตัวอย่าง: anthopic

'''toml
UPSTREAM_URL = "https://api.anthropic.com" 
UPSTREAM_AUTH_HEADER = "x-api-key" 
CORS_EXTRA_HEADERS = "anthropic-version"" 

```
### ตัวอย่าง: รองรับ OpenAI
'''toml
UPSTREAM_URL = "https://api.openai.com" 
UPSTREAM_AUTH_HEADER = "การอนุญาต" 
UPSTREAM_AUTH_PREFIX = "ผู้ถือ" 
```

## การใช้งานในการดําเนินการของ GitHub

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

## การทดสอบ

```bash
การทดสอบ NPM
```

## ติดตั้ง

```bash
NPX Wrangler ลับ UPSTREAM_API_KEY
npm รัน deploy
```

## งบประมาณโทเค็นและการจํากัดอัตราค่าบริการ

โทเค็น OIDC แต่ละตัวจะถูกติดตามโดยคําร้อง 'jti' (JWT ID) โดยใช้วัตถุที่ทนทานซึ่งให้ข้อมูลดังนี้: 
- **งบประมาณ**: แต่ละโทเค็นจํากัดที่คําขอทั้งหมด 'MAX_REQUESTS_PER_TOKEN' (ค่าเริ่มต้น: 200)เมื่อหมด พร็อกซีจะคืนค่า '429' พร้อม '{"error": "งบประมาณโทเค็นหมด"}' 
- **ขีดจํากัดอัตรา**: แต่ละโทเค็นจํากัดที่คําขอ 'RATE_LIMIT_PER_SECOND' ต่อวินาที (ค่าเริ่มต้น: 2)เมื่อเกิน พร็อกซีจะคืนค่า '429' พร้อม '{"error": "Rate limit exceeded"}' และส่วนหัว 'Retry-After: 1' 
ทั้งสองข้อจํากัดถูกบังคับใช้แบบอะตอม — วัตถุทนทานจะประมวลผลคําขอทีละคําขอต่อโทเค็น ดังนั้นจึงไม่มีเงื่อนไขการแข่งขัน 
## อายุโทเค็นเทียบกับวันหมดอายุ
พร็อกซีจะบังคับใช้**ทั้งสองประตู** และต้องผ่านโทเค็นแต่ละประตู: 
1. ข้อเรียกร้อง 'exp' ของ IdP (บังคับใช้เสมอ) 
2. ขีดจํากัด 'MAX_TOKEN_AGE_SECONDS' ของผู้ปฏิบัติงานที่ 'iat' เมื่อกําหนดค่า (ค่าเริ่มต้น '1200's = 20 นาที) 
'MAX_TOKEN_AGE_SECONDS' เป็นขอบเขตบนที่เข้มงวดกว่า *เหนือ* 'exp' — ไม่สามารถขยายโทเค็นเกิน 'exp' ได้สําหรับเวิร์กโฟลว์ที่ยาวกว่าอายุโทเค็นของ IdP (GitHub OIDC ออก 'exp = iat + 300' ≈ 5 นาที) รีเฟรชโทเค็น OIDC แทนที่จะพึ่ง 'MAX_TOKEN_AGE_SECONDS' เพื่อรับโทเค็นหมดอายุ
