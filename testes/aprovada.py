"""Procura uma rodada de testar.yml que aprovou exatamente este commit.

Escreve `rodada=<id>`, ou `rodada=` se não houver. Qualquer dúvida conta como
não haver: aí o release compila e testa tudo de novo.
"""
import json, os, subprocess, sys

# Tudo que uma rodada precisa ter passado. Teste novo em testar.yml entra aqui.
TRABALHOS = {
    "android",
    *(f"linux ({t})" for t in ("pacote", "unidade", "transmissao", "pagina")),
    *(f"windows ({t})" for t in ("pacote", "unidade", "navegador", "janela", "tela", "eco", "instalador", "loja")),
}

# O que ela precisa ter guardado: os três programas e, dos testes que não esperam o
# AppImage pelo `needs`, o hash do que cada um usou.
ARQUIVOS = ("final-linux", "final-windows", "final-android", "testado-linux-transmissao", "testado-linux-pagina", "testado-android")


def motivo_para_recusar(commit, repo, rodada, trabalhos, arquivos):
    if rodada["head_sha"] != commit:
        return "é de outro commit"
    if (rodada.get("head_repository") or {}).get("full_name") != repo or rodada["event"] not in ("push", "workflow_dispatch"):
        return "não veio deste repositório"
    if rodada["status"] != "completed" or rodada["conclusion"] != "success":
        return "não foi aprovada"
    if ruins := [t["name"] for t in trabalhos if t["conclusion"] != "success"]:
        return f"não passou em {ruins}"
    if faltam := TRABALHOS - {t["name"] for t in trabalhos}:
        return f"não rodou {sorted(faltam)}"
    validos = {a["name"] for a in arquivos if not a["expired"]}
    if faltam := {f"{s}-{commit}" for s in ARQUIVOS} - validos:
        return f"não tem mais {sorted(faltam)}"
    return None


def api(caminho):
    return json.loads(subprocess.run(["gh", "api", caminho], check=True, capture_output=True, text=True).stdout)


def procurar(commit, repo):
    base = f"repos/{repo}/actions"
    rodadas = api(f"{base}/workflows/testar.yml/runs?head_sha={commit}&per_page=50")["workflow_runs"]
    # A mais antiga: o release e, depois, quem assina precisam chegar à mesma, e a
    # rodada de main do mesmo commit pode acabar entre um e outro.
    for r in sorted(rodadas, key=lambda r: r["id"]):
        trabalhos = api(f"{base}/runs/{r['id']}/jobs?filter=latest&per_page=100")["jobs"]
        arquivos = api(f"{base}/runs/{r['id']}/artifacts?per_page=100")["artifacts"]
        motivo = motivo_para_recusar(commit, repo, r, trabalhos, arquivos)
        print(f"rodada {r['id']}: {motivo or 'aprovada'}", file=sys.stderr)
        if not motivo:
            return r["id"]
    return ""


if __name__ == "__main__":
    try:
        achada = procurar(sys.argv[1], os.environ["GITHUB_REPOSITORY"])
    except Exception as e:
        print(f"não consegui procurar: {e}", file=sys.stderr)
        achada = ""
    print(f"rodada={achada}")
