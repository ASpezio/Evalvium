// CPP_MARK: a tiny example for inspecting a multi-file submission.
struct Totals {
    int points;
};

/* int not_a_function() { } */
int total(const Totals& entry) {
    return entry.points;
}
