-- 0009 · Every organisation starts with somewhere to begin and somewhere to
--        end.
--
-- `refs` points at an environment, and an organisation with no environments
-- can never promote anything — so the two mandatory ones exist from the moment
-- the org row does, whoever created it: the signup flow, a seed script, or a
-- test. A trigger rather than application code because there is more than one
-- way to create an org and only one of them is the api.
--
-- Just the two the schema calls mandatory (0003): `draft`, where a workflow is
-- worked on and which holds no pointer, and `prod`, which is live. Everything
-- between them — dev, qa, staging, uat, preprod — is the customer's pipeline
-- to define, and ranks are spaced so those fit without renumbering.

CREATE OR REPLACE FUNCTION app_seed_environments() RETURNS trigger
LANGUAGE plpgsql AS
$$
BEGIN
  INSERT INTO environments (org_id, slug, name, rank, kind, mandatory, description)
  VALUES
    (NEW.id, 'draft', 'Draft', 0, 'draft', true,
     'Where every workflow starts. The working copy in the editor; holds no pointer.'),
    (NEW.id, 'prod', 'Production', 100, 'protected', true,
     'Live. Promotion requires confirmation.')
  ON CONFLICT (org_id, slug) DO NOTHING;
  RETURN NEW;
END
$$;

DROP TRIGGER IF EXISTS orgs_seed_environments ON orgs;
CREATE TRIGGER orgs_seed_environments
AFTER INSERT ON orgs
FOR EACH ROW EXECUTE FUNCTION app_seed_environments();

-- Organisations that already exist (dev databases, and the one in CI that is
-- migrated before anything is seeded).
INSERT INTO environments (org_id, slug, name, rank, kind, mandatory, description)
SELECT o.id, 'draft', 'Draft', 0, 'draft', true,
       'Where every workflow starts. The working copy in the editor; holds no pointer.'
FROM orgs o
ON CONFLICT (org_id, slug) DO NOTHING;

INSERT INTO environments (org_id, slug, name, rank, kind, mandatory, description)
SELECT o.id, 'prod', 'Production', 100, 'protected', true,
       'Live. Promotion requires confirmation.'
FROM orgs o
ON CONFLICT (org_id, slug) DO NOTHING;
