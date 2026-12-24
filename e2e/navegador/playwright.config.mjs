// T144: o Playwright, só com o Chromium da imagem oficial (a versão do
// pacote é a da imagem: mcr.microsoft.com/playwright:v1.64.1-noble).
export default {
  testDir: ".",
  testMatch: "*.spec.mjs",
  timeout: 30_000,
  expect: { timeout: 10_000 },
  retries: 0,
  workers: 2,
  reporter: [["list"]],
  use: {
    baseURL: process.env.TITAN_URL ?? "http://127.0.0.1:18890",
    browserName: "chromium",
    trace: "retain-on-failure",
  },
};
