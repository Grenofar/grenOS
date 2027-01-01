#!/bin/sh
# La protection du dépôt sur GitHub : voir docs/PUBLICATION.md.
#
#   sh scripts/proteger-depot.sh              dit ce qui est, et ce qui changerait
#   sh scripts/proteger-depot.sh --appliquer  le fait (il faut être propriétaire)
#
# Il ne touche à AUCUN secret : GitHub ne les rend pas, même à leur
# propriétaire. Les déplacer se fait à la main. Le relancer ne casse rien.
set -eu
DEPOT=${GRENOS_DEPOT:-Grenofar/grenOS}
ENV=publication
REGLE="main protegee"
APPLIQUER=non
case "${1:-}" in "") ;; --appliquer) APPLIQUER=oui ;; *) echo "usage : $0 [--appliquer]" >&2; exit 2 ;; esac

# Rien, et non le message d'erreur, quand la chose n'existe pas.
lire() { if r=$(gh api "repos/$DEPOT/$1" --jq "$2" 2>/dev/null); then printf '%s' "$r"; fi; }

echo "Dépôt : $DEPOT"
echo
BRANCHES=$(lire "environments/$ENV/deployment-branch-policies" '[.branch_policies[].name] | sort | join(" ")')
echo "L'environnement « $ENV » s'ouvre à : ${BRANCHES:-personne (il n existe pas, ou est ouvert à toutes les branches)}"
NUMERO=$(lire rulesets ".[] | select(.name == \"$REGLE\") | .id")
echo "La règle « $REGLE » : ${NUMERO:-absente}"
echo "Secrets du DÉPÔT (lisibles depuis toute branche) : $(lire actions/secrets '[.secrets[].name] | join(" ")')"
echo "Secrets de « $ENV » (main seulement) : $(lire "environments/$ENV/secrets" '[.secrets[].name] | join(" ")')"

if [ "$APPLIQUER" = non ]; then
    echo
    echo "Avec --appliquer :"
    echo "  1. « $ENV » ne s'ouvre qu'à la branche main ;"
    echo "  2. main : une demande de fusion obligatoire, ni réécriture ni suppression."
    exit 0
fi

echo
printf '%s' '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}' \
    | gh api -X PUT "repos/$DEPOT/environments/$ENV" --input - >/dev/null
for id in $(gh api "repos/$DEPOT/environments/$ENV/deployment-branch-policies" --jq '.branch_policies[] | select(.name != "main") | .id'); do
    gh api -X DELETE "repos/$DEPOT/environments/$ENV/deployment-branch-policies/$id" >/dev/null
done
if [ "$(lire "environments/$ENV/deployment-branch-policies" '[.branch_policies[].name] | index("main") != null')" != true ]; then
    gh api -X POST "repos/$DEPOT/environments/$ENV/deployment-branch-policies" -f name=main -f type=branch >/dev/null
fi
echo "fait : « $ENV » ne s'ouvre qu'à main"

CORPS=$(cat <<FIN
{"name":"$REGLE","target":"branch","enforcement":"active",
 "conditions":{"ref_name":{"include":["~DEFAULT_BRANCH"],"exclude":[]}},
 "rules":[{"type":"deletion"},{"type":"non_fast_forward"},
  {"type":"pull_request","parameters":{"required_approving_review_count":0,
   "dismiss_stale_reviews_on_push":false,"require_code_owner_review":false,
   "require_last_push_approval":false,"required_review_thread_resolution":false}}]}
FIN
)
if [ -n "$NUMERO" ]; then
    printf '%s' "$CORPS" | gh api -X PUT "repos/$DEPOT/rulesets/$NUMERO" --input - >/dev/null
else
    printf '%s' "$CORPS" | gh api -X POST "repos/$DEPOT/rulesets" --input - >/dev/null
fi
echo "fait : main ne se change que par une demande de fusion"
echo
echo "RESTE À LA MAIN : remettre les secrets dans « $ENV », puis les effacer du dépôt."
