// expect: 10:1 syntactic unexpected-token
void main() {
#ifdef A
    if (a) {
#else
    if (b) {
#endif
        x = 1;
    }
}
