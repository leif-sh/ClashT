import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type {
  CompositeHealth,
  CompositeMemberInput,
  CompositePreview,
  Profile,
} from "../../shared/api/profiles";

interface Props {
  profiles: Profile[];
  busy: boolean;
  onPreview: (
    name: string,
    members: CompositeMemberInput[],
  ) => Promise<CompositePreview | null>;
  onCreate: (name: string, members: CompositeMemberInput[]) => Promise<unknown>;
  onUpdate: (id: string, members: CompositeMemberInput[]) => Promise<unknown>;
  onGetHealth: (id: string) => Promise<CompositeHealth | null>;
}

export function CompositeProfileDialog({
  profiles,
  busy,
  onPreview,
  onCreate,
  onUpdate,
  onGetHealth,
}: Props) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [members, setMembers] = useState<CompositeMemberInput[]>([]);
  const [preview, setPreview] = useState<CompositePreview | null>(null);
  const candidates = useMemo(
    () => profiles.filter((profile) => profile.source_kind !== "composite"),
    [profiles],
  );

  const reset = () => {
    setEditingId(null);
    setName("");
    setMembers([]);
    setPreview(null);
  };

  const openCreate = () => {
    reset();
    dialog.current?.showModal();
  };

  const openEdit = async (profile: Profile) => {
    const health = await onGetHealth(profile.id);
    if (!health) return;
    setEditingId(profile.id);
    setName(profile.name);
    setMembers(
      health.members
        .sort((left, right) => left.order - right.order)
        .map(({ profile_id, alias, enabled, order }) => ({
          profile_id,
          alias,
          enabled,
          order,
        })),
    );
    setPreview(null);
    dialog.current?.showModal();
  };

  const toggleMember = (profile: Profile) => {
    setPreview(null);
    setMembers((current) => {
      const exists = current.some((member) => member.profile_id === profile.id);
      if (exists) {
        return current
          .filter((member) => member.profile_id !== profile.id)
          .map((member, order) => ({ ...member, order }));
      }
      return [
        ...current,
        {
          profile_id: profile.id,
          alias: profile.name.slice(0, 48),
          enabled: true,
          order: current.length,
        },
      ];
    });
  };

  const updateMember = (
    profileId: string,
    change: Partial<CompositeMemberInput>,
  ) => {
    setPreview(null);
    setMembers((current) =>
      current.map((member) =>
        member.profile_id === profileId ? { ...member, ...change } : member,
      ),
    );
  };

  const move = (index: number, offset: number) => {
    const target = index + offset;
    if (target < 0 || target >= members.length) return;
    setPreview(null);
    setMembers((current) => {
      const next = [...current];
      [next[index], next[target]] = [next[target], next[index]];
      return next.map((member, order) => ({ ...member, order }));
    });
  };

  const submit = async () => {
    const result = editingId
      ? await onUpdate(editingId, members)
      : await onCreate(name, members);
    if (result) dialog.current?.close();
  };

  return (
    <>
      <div className="composite-profile-entry">
        <div>
          <p className="eyebrow">{t("profiles.composite.eyebrow")}</p>
          <h2>{t("profiles.composite.title")}</h2>
          <p>{t("profiles.composite.description")}</p>
        </div>
        <button
          className="primary"
          disabled={busy || candidates.length < 2}
          onClick={openCreate}
        >
          {t("profiles.composite.create")}
        </button>
      </div>

      <div className="composite-edit-shortcuts">
        {profiles
          .filter((profile) => profile.source_kind === "composite")
          .map((profile) => (
            <button key={profile.id} onClick={() => void openEdit(profile)}>
              {t("profiles.composite.edit", { name: profile.name })}
            </button>
          ))}
      </div>

      <dialog
        className="composite-dialog"
        ref={dialog}
        onClose={reset}
        aria-labelledby="composite-dialog-title"
      >
        <form method="dialog" onSubmit={(event) => event.preventDefault()}>
          <div className="panel-heading">
            <div>
              <p className="eyebrow">{t("profiles.composite.eyebrow")}</p>
              <h2 id="composite-dialog-title">
                {editingId
                  ? t("profiles.composite.editTitle")
                  : t("profiles.composite.createTitle")}
              </h2>
            </div>
            <button type="button" onClick={() => dialog.current?.close()}>
              {t("profiles.cancel")}
            </button>
          </div>
          <label>
            {t("profiles.name")}
            <input
              disabled={editingId !== null}
              maxLength={80}
              required
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>

          <div className="composite-candidates">
            {candidates.map((profile) => {
              const selected = members.some(
                (member) => member.profile_id === profile.id,
              );
              return (
                <label key={profile.id}>
                  <input
                    checked={selected}
                    type="checkbox"
                    onChange={() => toggleMember(profile)}
                  />
                  <span>
                    <strong>{profile.name}</strong>
                    <small>{t(`profiles.source.${profile.source_kind}`)}</small>
                  </span>
                </label>
              );
            })}
          </div>

          <div className="composite-members">
            {members.map((member, index) => {
              const profile = candidates.find(
                (candidate) => candidate.id === member.profile_id,
              );
              return (
                <div className="composite-member-row" key={member.profile_id}>
                  <span className="composite-order">{index + 1}</span>
                  <label>
                    <span>{t("profiles.composite.alias")}</span>
                    <input
                      maxLength={48}
                      required
                      value={member.alias}
                      onChange={(event) =>
                        updateMember(member.profile_id, {
                          alias: event.target.value,
                        })
                      }
                    />
                  </label>
                  <label className="inline-toggle">
                    <input
                      checked={member.enabled}
                      type="checkbox"
                      onChange={(event) =>
                        updateMember(member.profile_id, {
                          enabled: event.target.checked,
                        })
                      }
                    />
                    {t("profiles.composite.enabled")}
                  </label>
                  <span className="member-state">
                    {profile?.last_success_at
                      ? t("profiles.composite.readyMember")
                      : t("profiles.composite.unreadyMember")}
                  </span>
                  <div className="actions compact-actions">
                    <button
                      disabled={index === 0}
                      type="button"
                      aria-label={t("profiles.composite.moveUp")}
                      onClick={() => move(index, -1)}
                    >
                      ↑
                    </button>
                    <button
                      disabled={index === members.length - 1}
                      type="button"
                      aria-label={t("profiles.composite.moveDown")}
                      onClick={() => move(index, 1)}
                    >
                      ↓
                    </button>
                  </div>
                </div>
              );
            })}
          </div>

          {preview && (
            <div className="composite-preview" role="status">
              <strong>{t("profiles.composite.previewTitle")}</strong>
              <span>
                {t("profiles.composite.previewCounts", {
                  nodes: preview.node_count,
                  providers: preview.provider_count,
                })}
              </span>
              <span>
                {t("profiles.composite.previewGroups", {
                  groups: preview.group_names.join(", "),
                })}
              </span>
              {preview.warnings.length > 0 && (
                <span className="warning-text">
                  {t("profiles.composite.previewWarnings", {
                    count: preview.warnings.length,
                  })}
                </span>
              )}
            </div>
          )}

          <div className="actions composite-dialog-actions">
            <button
              disabled={busy || members.length < 2 || !name.trim()}
              type="button"
              onClick={() => void onPreview(name, members).then(setPreview)}
            >
              {t("profiles.composite.preview")}
            </button>
            <button
              className="primary"
              disabled={
                busy ||
                members.length < 2 ||
                !members.some((member) => member.enabled) ||
                !name.trim()
              }
              type="button"
              onClick={() => void submit()}
            >
              {t("profiles.save")}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}
