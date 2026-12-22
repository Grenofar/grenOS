# L'invite de grenOS Serveur, pour bash en interactif seulement.
case $- in *i*) ;; *) return 0 2>/dev/null || exit 0 ;; esac
[ -n "$BASH_VERSION" ] || return 0
_gs_fin() {
    local c=$?
    if [ "$c" = 0 ]; then _gs_code=; else _gs_code=" [$c]"; fi
}
PROMPT_COMMAND=_gs_fin
PS1='\[\e[95m\]\h\[\e[0m\] \[\e[94m\]\w\[\e[91m\]${_gs_code}\[\e[0m\] \$ '
alias ls='ls --color=auto' ll='ls -lh --color=auto' grep='grep --color=auto'
