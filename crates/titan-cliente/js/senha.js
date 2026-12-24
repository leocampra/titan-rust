// A senha no formulário (T195): o botão de ver o que se digitou e o medidor
// de força. Quem escreve a página põe os dois, com `hidden`, ao lado do campo:
//
//   <input id="senha" name="senha" type="password">
//   <meter data-titan-forca="senha" min="0" max="4" low="2" high="3" optimum="4"
//          aria-label="Força da senha" hidden></meter>
//   <button type="button" data-titan-mostra="senha" hidden>Ver a senha</button>
//
// Sem JavaScript eles não fariam nada, e por isso só aparecem aqui. O texto é
// o da página, no idioma dela: o botão não troca de nome, e o `aria-pressed`
// diz se está ligado.
//
// O medidor é uma ajuda a quem digita. Quem recusa a senha curta ou das mais
// usadas nos vazamentos é o servidor (`senha.comum`).

const REPETICAO_MAXIMA = 4;

/**
 * De 0 (vazia) a 4 (forte), pelo tamanho do que não é repetição nem
 * sequência: `abcabcabcabc` e `123456789012` valem quase nada.
 */
export function forca(senha) {
  const c = [...senha.toLowerCase()];
  if (c.length === 0) return 0;
  let novos = 0;
  for (let i = 0; i < c.length; i++) {
    let previsto = i > 0 && Math.abs(c[i].codePointAt(0) - c[i - 1].codePointAt(0)) === 1;
    for (let n = 1; n <= REPETICAO_MAXIMA && !previsto; n++) {
      previsto = i >= n && c[i] === c[i - n];
    }
    if (!previsto) novos++;
  }
  if (c.length < 12 || novos < 6) return 1;
  if (novos < 10) return 2;
  return novos < 15 ? 3 : 4;
}

function campo_de(el, atributo) {
  const campo = document.getElementById(el.getAttribute(atributo));
  return campo instanceof HTMLInputElement ? campo : null;
}

function mede(medidor) {
  medidor.value = forca(campo_de(medidor, "data-titan-forca")?.value ?? "");
}

function mostra(botao, ligado) {
  const campo = campo_de(botao, "data-titan-mostra");
  if (!campo) return;
  campo.type = ligado ? "text" : "password";
  botao.setAttribute("aria-pressed", String(ligado));
}

/** Esconde de novo: um campo de texto entraria no histórico do navegador. */
export function esconde_senhas(form) {
  for (const botao of form.querySelectorAll('[data-titan-mostra][aria-pressed="true"]')) mostra(botao, false);
}

function ao_clicar(evento) {
  const botao = evento.target.closest?.("[data-titan-mostra]");
  if (botao) mostra(botao, botao.getAttribute("aria-pressed") !== "true");
}

function ao_digitar(evento) {
  for (const medidor of document.querySelectorAll("[data-titan-forca]")) {
    if (medidor.getAttribute("data-titan-forca") === evento.target.id) mede(medidor);
  }
}

/** Mostra os botões e os medidores que têm campo. Pode rodar de novo. */
export function prepara_senhas() {
  document.addEventListener("click", ao_clicar);
  document.addEventListener("input", ao_digitar);
  for (const botao of document.querySelectorAll("[data-titan-mostra]")) {
    const campo = campo_de(botao, "data-titan-mostra");
    if (!campo) continue;
    botao.setAttribute("aria-controls", campo.id);
    botao.setAttribute("aria-pressed", String(campo.type === "text"));
    botao.hidden = false;
  }
  for (const medidor of document.querySelectorAll("[data-titan-forca]")) {
    if (!campo_de(medidor, "data-titan-forca")) continue;
    mede(medidor);
    medidor.hidden = false;
  }
}
