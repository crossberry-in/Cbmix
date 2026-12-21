import { chromium, type Browser, type Page } from 'playwright'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { launchWebScaffold, type WebScaffold } from './scaffold.ts'

describe('web startup without a configured model provider', () => {
  let scaffold: WebScaffold
  let browser: Browser
  let page: Page

  beforeAll(async () => {
    scaffold = await launchWebScaffold({
      deepSeekMissingCredential: true,
      credentialOnboarding: false,
    })
    browser = await chromium.launch()
    page = await browser.newPage()
    await page.goto(scaffold.authenticatedUrl, { waitUntil: 'load' })
  }, 120_000)

  afterAll(async () => {
    await browser?.close()
    await scaffold?.close()
  })

  it('opens the browser workspace without forcing DeepSeek sign-in or API-key setup', async () => {
    await page.waitForSelector('[class*="frame"]', { timeout: 30_000 })
    expect(await page.getByRole('dialog').count()).toBe(0)
    expect(await page.locator('#root').evaluate(root => (root as HTMLElement).inert)).toBe(false)
  }, 60_000)
})
