REVOKE ALL ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO kyss_profile;
CREATE TABLE public.profiles (
 subject text PRIMARY KEY CHECK (length(subject)=64),
 revision uuid NOT NULL DEFAULT gen_random_uuid(),
 document jsonb NOT NULL CHECK (octet_length(document::text)<=131072),
 updated_at timestamptz NOT NULL DEFAULT now()
);
GRANT SELECT,INSERT,UPDATE,DELETE ON public.profiles TO kyss_profile;
