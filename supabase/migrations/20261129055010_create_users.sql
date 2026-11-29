begin;

create table public.users (
    id uuid primary key references auth.users(id) on delete cascade,
    email text not null,
    display_name text not null default '' check (char_length(display_name) <= 80),
    created_at timestamptz not null default now()
);

alter table public.users enable row level security;
revoke all on table public.users from anon, authenticated;
grant select on table public.users to authenticated;
grant update (display_name) on table public.users to authenticated;

create policy users_select_own on public.users for select to authenticated
    using ((select auth.uid()) = id);
create policy users_update_own on public.users for update to authenticated
    using ((select auth.uid()) = id) with check ((select auth.uid()) = id);

create function public.handle_new_auth_user()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
    insert into public.users (id, email, display_name)
    values (new.id, coalesce(new.email, ''), left(coalesce(new.raw_user_meta_data ->> 'display_name', ''), 80));
    return new;
end;
$$;
revoke all on function public.handle_new_auth_user() from public, anon, authenticated;

create trigger on_auth_user_created after insert on auth.users
    for each row execute function public.handle_new_auth_user();

create function public.sync_auth_user_email()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
    update public.users set email = coalesce(new.email, '') where id = new.id;
    return new;
end;
$$;
revoke all on function public.sync_auth_user_email() from public, anon, authenticated;
create trigger on_auth_user_email_updated after update of email on auth.users
    for each row execute function public.sync_auth_user_email();

insert into public.users (id, email, display_name)
select id, coalesce(email, ''), left(coalesce(raw_user_meta_data ->> 'display_name', ''), 80)
from auth.users on conflict (id) do nothing;

commit;
