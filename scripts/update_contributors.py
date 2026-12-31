"""Rebuild the contributor table between the markers in README.md."""

import json
import os
import re
import urllib.request

START, END = "<!-- contributors:start -->", "<!-- contributors:end -->"
PER_ROW = 6


def fetch(repo):
    people, page = [], 1
    while True:
        url = f"https://api.github.com/repos/{repo}/contributors?per_page=100&page={page}"
        request = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json"})
        if token := os.environ.get("GITHUB_TOKEN"):
            request.add_header("Authorization", f"Bearer {token}")
        with urllib.request.urlopen(request, timeout=30) as response:
            batch = json.load(response)
        people += batch
        if len(batch) < 100:
            # Bots such as Dependabot are not listed.
            return [person for person in people if person["type"] == "User"]
        page += 1


def add_author(people):
    """Add the merged PR's author, whom GitHub's cached list may not include yet."""
    path = os.environ.get("GITHUB_EVENT_PATH")
    if not path:
        return people
    with open(path, encoding="utf-8") as file:
        pull = json.load(file).get("pull_request") or {}
    author = pull.get("user")
    if not pull.get("merged") or not author or author["type"] != "User":
        return people
    if any(person["login"] == author["login"] for person in people):
        return people
    return people + [author]


def table(people):
    lines = ["<table>"]
    for i in range(0, len(people), PER_ROW):
        lines.append("  <tr>")
        for person in people[i : i + PER_ROW]:
            name, url = person["login"], person["html_url"]
            lines.append(
                f'    <td align="center"><a href="{url}">'
                f'<img src="{person["avatar_url"]}" width="80" height="80" alt=""><br>'
                f"<sub><b>{name}</b></sub></a></td>"
            )
        lines.append("  </tr>")
    return "\n".join(lines + ["</table>"])


def update(readme, people):
    pattern = re.compile(f"{START}.*?{END}", re.DOTALL)
    if not pattern.search(readme):
        raise SystemExit("README.md is missing the contributor markers")
    return pattern.sub(lambda _: f"{START}\n{table(people)}\n{END}", readme)


if __name__ == "__main__":
    people = add_author(fetch(os.environ["GITHUB_REPOSITORY"]))
    if not people:
        raise SystemExit("GitHub returned no contributors; README left unchanged")
    with open("README.md", encoding="utf-8") as file:
        readme = file.read()
    with open("README.md", "w", encoding="utf-8", newline="\n") as file:
        file.write(update(readme, people))
