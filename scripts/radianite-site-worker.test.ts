// @vitest-environment node
import { describe, expect, it, vi } from "vitest"
import worker from "./radianite-site-worker"

const host = "https://get.radcolor.dev"

describe("website routing", () => {
  it("preserves the public site and its canonical redirect", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response("site"))
    const env = { ASSETS: { fetch } }
    const redirect = await worker.fetch(new Request(host + "/radianite/"), env)
    expect(redirect.status).toBe(308)
    expect(redirect.headers.get("location")).toBe(host + "/radianite")

    const page = await worker.fetch(new Request(host + "/radianite"), env)
    expect(await page.text()).toBe("site")
    expect(fetch.mock.calls[0][0].url).toBe(host + "/")
    expect(
      (await worker.fetch(new Request(host + "/unrelated"), env)).status,
    ).toBe(404)
  })

  it("serves the former token endpoint as a missing static asset", async () => {
    const env = {
      ASSETS: {
        fetch: vi
          .fn()
          .mockResolvedValue(new Response("Not found", { status: 404 })),
      },
    }
    const response = await worker.fetch(
      new Request(host + "/radianite/api/discord/token"),
      env,
    )
    expect(response.status).toBe(404)
    expect(env.ASSETS.fetch.mock.calls[0][0].url).toBe(
      host + "/api/discord/token",
    )
  })
})
