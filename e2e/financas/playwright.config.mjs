// T198: os mesmos testes contra o mesmo programa em três bancos, ao mesmo
// tempo. Cada banco é um "projeto" do Playwright, com o endereço dele.
const portas = JSON.parse(process.env.PORTAS);

export default {
  testDir: ".",
  testMatch: "*.spec.mjs",
  timeout: 60_000,
  expect: { timeout: 10_000 },
  retries: 0,
  workers: 3,
  reporter: [["list"]],
  use: {
    browserName: "chromium",
    locale: "pt-BR",
    timezoneId: "America/Sao_Paulo",
    trace: "retain-on-failure",
  },
  projects: Object.entries(portas).map(([name, porta]) => ({
    name,
    use: { baseURL: `http://127.0.0.1:${porta}` },
  })),
};
