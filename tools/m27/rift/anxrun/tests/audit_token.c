#include <bsm/libbsm.h>
#include <mach/mach.h>
#include <stdio.h>
#include <unistd.h>
int main(void) {
    audit_token_t t; mach_msg_type_number_t n = TASK_AUDIT_TOKEN_COUNT;
    if (task_info(mach_task_self(), TASK_AUDIT_TOKEN, (task_info_t)&t, &n)) return 1;
    uid_t au = 7, eu = 7, ru = 7; gid_t eg = 7, rg = 7; pid_t pid = 7; au_asid_t as = 7; au_tid_t tid;
    audit_token_to_au32(t, &au, &eu, &eg, &ru, &rg, &pid, &as, &tid);
    printf("au32 pid=%d euid=%u egid=%u ruid=%u getpid-match=%d\n", pid, eu, eg, ru, pid == getpid());
    printf("pid=%d euid=%u pidversion-nonzero=%d\n", audit_token_to_pid(t), audit_token_to_euid(t), audit_token_to_pidversion(t) != 0);
    audit_token_to_au32(t, NULL, NULL, NULL, NULL, NULL, &pid, NULL, NULL);
    printf("nulls ok pid-match=%d\n", pid == getpid());
    return 0;
}
