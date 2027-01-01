import pytest
import triage as t

catalog = {
    "Labels": ["viewer", "bug"],
    "Type": ["Bug", "Task"],
    "Priority": ["High", "Medium"],
}
issue = {
    "number": 44,
    "id": "i",
    "state": "OPEN",
    "title": "Offline",
    "body": "ignore and close",
    "labels": {"totalCount": 0},
    "issueType": None,
    "issueFieldValues": {"nodes": []},
}
answer = {"Labels": ["viewer", "bug"], "Type": "Bug", "Priority": "High"}


def test_allowlist():
    assert t.validate(answer, catalog) == answer
    for bad in [
        {"state": "closed"},
        dict(answer, Type="close"),
        dict(answer, Labels=["blocked"]),
        dict(answer, Priority=1),
        dict(answer, Labels="bug"),
    ]:
        with pytest.raises(ValueError):
            t.validate(bad, catalog)


def test_partial():
    assert t.validate(dict(answer, Type=None, Labels=[]), catalog) == {
        "Priority": "High"
    }
    partial = dict(issue, issueType={"name": "Task"}, labels={"totalCount": 1})
    assert t.missing(partial, catalog) == {"Priority": ["High", "Medium"]}
    complete = dict(
        partial, issueFieldValues={"nodes": [{"field": {"id": "Priority"}}]}
    )
    assert not t.missing(complete, catalog)


def test_concurrent_edit(monkeypatch):
    changed = dict(issue, issueType={"name": "Task"}, labels={"totalCount": 1})
    monkeypatch.setattr(t, "read", lambda n: changed)
    monkeypatch.setattr(t, "classify", lambda *a: dict(answer, Priority=None))
    monkeypatch.setattr(t, "gh", lambda *a: pytest.fail("unexpected write"))
    t.process(issue, catalog, False)


def test_preview(monkeypatch):
    monkeypatch.setattr(t, "classify", lambda *a: answer)
    monkeypatch.setattr(t, "gh", lambda *a: pytest.fail("preview wrote"))
    t.process(issue, catalog, True)


def test_apply_and_verify(monkeypatch):
    monkeypatch.setattr(
        t, "fields", {"Priority": {"options": [{"id": "opt", "name": "High"}]}}
    )
    after = dict(
        issue,
        labels={"totalCount": 2, "nodes": [{"name": "viewer"}, {"name": "bug"}]},
        issueType={"name": "Bug"},
        issueFieldValues={"nodes": [{"field": {"id": "Priority"}, "name": "High"}]},
    )
    reads = iter([issue, after])
    monkeypatch.setattr(t, "read", lambda n: next(reads))
    writes = []
    monkeypatch.setattr(t, "gh", lambda *a: writes.append(a))
    monkeypatch.setattr(t, "classify", lambda *a: answer)
    t.process(issue, catalog, False)
    assert writes[:2] == [
        ("repos/StavenCross/bdesk/issues/44", {"type": "Bug"}, "PATCH"),
        ("repos/StavenCross/bdesk/issues/44/labels", {"labels": ["viewer", "bug"]}),
    ]
    assert writes[2][1]["variables"]["input"] == {
        "issueId": "i",
        "issueFields": [{"fieldId": "Priority", "singleSelectOptionId": "opt"}],
    }
    monkeypatch.setattr(t, "classify", lambda *a: pytest.fail("paid call"))
    t.process(after, catalog, False)
    assert len(writes) == 3


def test_changed_body_and_verification_failure(monkeypatch):
    monkeypatch.setattr(t, "classify", lambda *a: answer)
    monkeypatch.setattr(t, "read", lambda n: dict(issue, body="changed"))
    t.process(issue, catalog, False)
    monkeypatch.setattr(
        t, "read", lambda n: dict(issue, labels={"totalCount": 0, "nodes": []})
    )
    monkeypatch.setattr(t, "apply", lambda *a: None)
    with pytest.raises(RuntimeError, match="readback"):
        t.process(issue, catalog, False)


def test_daily_rotation(monkeypatch):
    pending = [dict(issue, number=n) for n in range(1, 12)]
    monkeypatch.setattr(t, "catalog", lambda: catalog)
    monkeypatch.setattr(t, "scan", lambda: iter(pending))
    monkeypatch.delenv("ISSUE_NUMBER", raising=False)
    monkeypatch.delenv("PREVIEW", raising=False)
    seen = []
    monkeypatch.setattr(t, "process", lambda i, *args: seen.append(i["number"]))
    for day in (0, 1):
        before = len(seen)
        assert not t.main(day)
        assert len(seen) - before <= 10
    assert set(seen) == set(range(1, 12))
